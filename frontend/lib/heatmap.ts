import type { CallRecord, Employee, TimelineEvent, UpdateRow } from "./types";

export type HeatmapMetric = "calls" | "checkins" | "blockers" | "windows";
export type HeatmapRange = "today" | "week" | "month";
export type DensityLevel = 0 | 1 | 2 | 3 | 4 | 5;

export type SourceCounts = {
  live: number;
  simulated: number;
  seed: number;
};

export type HeatmapCell = {
  dayIndex: number;
  dayLabel: string;
  hour: number;
  count: number;
  level: DensityLevel;
  sources: SourceCounts;
  blockers: number;
  failedCalls: number;
};

export type LegendStep = {
  level: DensityLevel;
  label: string;
};

export type HeatmapData = {
  metric: HeatmapMetric;
  range: HeatmapRange;
  cells: HeatmapCell[][];
  totalCount: number;
  sources: SourceCounts;
  maxCount: number;
  legend: LegendStep[];
  activeDayIndex: number;
  consentedCount: number;
};

export type HeatmapInput = {
  calls: CallRecord[];
  updates: UpdateRow[];
  timeline: TimelineEvent[];
  employees: Employee[];
  anchorDate: string;
  metric: HeatmapMetric;
  range: HeatmapRange;
};

export const DAY_LABELS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;
export const HOURS = Array.from({ length: 24 }, (_, i) => i);

const FAILED_CALL_STATUSES = new Set(["failed", "no_answer", "busy", "no_response", "cancelled"]);

function emptySources(): SourceCounts {
  return { live: 0, simulated: 0, seed: 0 };
}

function addSource(target: SourceCounts, source: keyof SourceCounts, amount = 1) {
  target[source] += amount;
}

export function normalizeSource(raw: string | null | undefined): keyof SourceCounts {
  if (raw === "simulated") return "simulated";
  if (raw === "seed") return "seed";
  return "live";
}

export function shiftIsoDate(iso: string, days: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return iso;
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10);
}

export function dayIndexFromIsoDate(iso: string): number {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return 0;
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  // Convert JS Sun=0..Sat=6 to Mon=0..Sun=6
  return (d.getUTCDay() + 6) % 7;
}

export type ParsedStamp = {
  dateStr: string;
  dayIndex: number;
  hour: number;
};

/**
 * Parses an operational timestamp into IST date, Mon=0..Sun=6 weekday, and 0..23 hour.
 * Never fabricates a timestamp when the input is null, empty, or malformed.
 */
export function parseOperationalTimestamp(raw: string | null | undefined): ParsedStamp | null {
  if (!raw || typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;

  // Explicit timezone offset or UTC 'Z': convert to Asia/Kolkata (IST)
  const hasZone = /(?:Z|[+-]\d{2}:?\d{2})$/i.test(trimmed);
  if (hasZone) {
    const parsed = new Date(trimmed);
    if (Number.isNaN(parsed.getTime())) return null;
    try {
      const parts = new Intl.DateTimeFormat("en-CA", {
        timeZone: "Asia/Kolkata",
        year: "numeric",
        month: "2-digit",
        day: "2-digit",
        hour: "2-digit",
        hour12: false,
      }).formatToParts(parsed);
      const year = parts.find((p) => p.type === "year")?.value;
      const month = parts.find((p) => p.type === "month")?.value;
      const day = parts.find((p) => p.type === "day")?.value;
      const hourRaw = parts.find((p) => p.type === "hour")?.value;
      if (!year || !month || !day || !hourRaw) return null;
      const hour = Number(hourRaw) % 24;
      if (!Number.isInteger(hour) || hour < 0 || hour > 23) return null;
      const dateStr = `${year}-${month}-${day}`;
      return { dateStr, dayIndex: dayIndexFromIsoDate(dateStr), hour };
    } catch {
      return null;
    }
  }

  // Naive local/SQLite timestamp (e.g. "2026-12-18 09:30:00" or "2026-12-18T09:30"):
  // keep the stored clock as-is (consistent with lib/brief.ts formatStamp).
  const match = /^(\d{4}-\d{2}-\d{2})[T ](\d{2}):(\d{2})/.exec(trimmed);
  if (!match) return null;
  const dateStr = match[1];
  const hour = Number(match[2]);
  if (!Number.isInteger(hour) || hour < 0 || hour > 23) return null;
  return { dateStr, dayIndex: dayIndexFromIsoDate(dateStr), hour };
}

export function isDateInRange(dateStr: string, anchorDate: string, range: HeatmapRange): boolean {
  if (!dateStr || !anchorDate) return false;
  if (range === "today") return dateStr === anchorDate;
  const lookbackDays = range === "week" ? 6 : 29;
  const start = shiftIsoDate(anchorDate, -lookbackDays);
  return dateStr >= start && dateStr <= anchorDate;
}

function parseHm(raw: string | null | undefined): { hour: number; minute: number } | null {
  if (!raw) return null;
  const m = /^(\d{1,2}):(\d{2})/.exec(raw.trim());
  if (!m) return null;
  const hour = Number(m[1]);
  const minute = Number(m[2]);
  if (hour < 0 || hour > 23 || minute < 0 || minute > 59) return null;
  return { hour, minute };
}

function tzOffsetMinutes(tzName: string, anchorDate: string): number | null {
  if (!tzName || tzName === "Asia/Kolkata" || tzName === "IST") return 330;
  try {
    const ref = new Date(`${anchorDate}T12:00:00Z`);
    const parts = new Intl.DateTimeFormat("en-US", {
      timeZone: tzName,
      timeZoneName: "shortOffset",
    }).formatToParts(ref);
    const tzPart = parts.find((p) => p.type === "timeZoneName")?.value ?? "";
    if (tzPart === "GMT" || tzPart === "UTC") return 0;
    const m = /GMT([+-])(\d{1,2})(?::?(\d{2}))?/.exec(tzPart);
    if (!m) return null;
    const sign = m[1] === "-" ? -1 : 1;
    const h = Number(m[2]);
    const min = Number(m[3] ?? "0");
    return sign * (h * 60 + min);
  } catch {
    return null;
  }
}

/**
 * Returns the IST hours [0..23] covered by an employee's calling window.
 */
function callingWindowHoursIST(employee: Employee, anchorDate: string): number[] {
  const start = parseHm(employee.calling_window_start);
  const end = parseHm(employee.calling_window_end);
  if (!start || !end) return [];

  const empOffset = tzOffsetMinutes(employee.timezone, anchorDate) ?? 330;
  const deltaMin = 330 - empOffset; // convert employee local time to IST (UTC+5:30)

  const startMin = start.hour * 60 + start.minute + deltaMin;
  const endMin = end.hour * 60 + end.minute + deltaMin;
  if (endMin < startMin) return [];

  const hours = new Set<number>();
  // Include hour h if the window covers any time within [h:00, h:59]
  const firstHour = Math.floor(startMin / 60);
  const lastHour = endMin % 60 === 0 && endMin > startMin ? Math.floor(endMin / 60) - 1 : Math.floor(endMin / 60);
  for (let h = firstHour; h <= lastHour; h++) {
    hours.add(((h % 24) + 24) % 24);
  }
  return Array.from(hours);
}

/**
 * Builds five perceptually uniform viridis step thresholds + explicit 0 state.
 */
export function buildLegendAndClassifier(maxCount: number): {
  legend: LegendStep[];
  classify: (count: number) => DensityLevel;
} {
  if (maxCount <= 5) {
    const thresholds = [1, 2, 3, 4, 5] as const;
    return {
      legend: [
        { level: 0, label: "0" },
        { level: 1, label: "1" },
        { level: 2, label: "2" },
        { level: 3, label: "3" },
        { level: 4, label: "4" },
        { level: 5, label: "5+" },
      ],
      classify: (count: number): DensityLevel => {
        if (count <= 0) return 0;
        if (count >= thresholds[4]) return 5;
        return count as DensityLevel;
      },
    };
  }

  if (maxCount <= 8) {
    // Matches the 1, 2, 3-4, 5-6, 7+ progression cleanly
    return {
      legend: [
        { level: 0, label: "0" },
        { level: 1, label: "1" },
        { level: 2, label: "2" },
        { level: 3, label: "3-4" },
        { level: 4, label: "5-6" },
        { level: 5, label: "7+" },
      ],
      classify: (count: number): DensityLevel => {
        if (count <= 0) return 0;
        if (count === 1) return 1;
        if (count === 2) return 2;
        if (count <= 4) return 3;
        if (count <= 6) return 4;
        return 5;
      },
    };
  }

  const step = Math.max(2, Math.ceil(maxCount / 5));
  const b1Max = step;
  const b2Max = step * 2;
  const b3Max = step * 3;
  const b4Max = step * 4;

  const rangeLabel = (lo: number, hi: number) => (lo === hi ? `${lo}` : `${lo}-${hi}`);

  return {
    legend: [
      { level: 0, label: "0" },
      { level: 1, label: rangeLabel(1, b1Max) },
      { level: 2, label: rangeLabel(b1Max + 1, b2Max) },
      { level: 3, label: rangeLabel(b2Max + 1, b3Max) },
      { level: 4, label: rangeLabel(b3Max + 1, b4Max) },
      { level: 5, label: `${b4Max + 1}+` },
    ],
    classify: (count: number): DensityLevel => {
      if (count <= 0) return 0;
      if (count <= b1Max) return 1;
      if (count <= b2Max) return 2;
      if (count <= b3Max) return 3;
      if (count <= b4Max) return 4;
      return 5;
    },
  };
}

export function buildHeatmapData(input: HeatmapInput): HeatmapData {
  const { calls, updates, timeline, employees, anchorDate, metric, range } = input;
  const activeDayIndex = dayIndexFromIsoDate(anchorDate);

  const cells: HeatmapCell[][] = DAY_LABELS.map((dayLabel, dayIndex) =>
    HOURS.map((hour) => ({
      dayIndex,
      dayLabel,
      hour,
      count: 0,
      level: 0 as DensityLevel,
      sources: emptySources(),
      blockers: 0,
      failedCalls: 0,
    }))
  );

  // Track operational source counts for the active range (always shown transparently in header).
  const headerSources = emptySources();

  // Always compute blockers per day/hour in range so the Calls tooltip can include blocker context.
  for (const u of updates) {
    const stamp = parseOperationalTimestamp(u.created_at);
    if (!stamp || !isDateInRange(stamp.dateStr, anchorDate, range)) continue;
    const blockerCount = Array.isArray(u.blockers) ? u.blockers.length : 0;
    if (blockerCount > 0) {
      cells[stamp.dayIndex][stamp.hour].blockers += blockerCount;
    }
  }

  let totalCount = 0;

  if (metric === "calls") {
    for (const c of calls) {
      const stamp = parseOperationalTimestamp(c.created_at);
      if (!stamp || !isDateInRange(stamp.dateStr, anchorDate, range)) continue;
      const cell = cells[stamp.dayIndex][stamp.hour];
      const src = normalizeSource(c.source);
      cell.count += 1;
      addSource(cell.sources, src, 1);
      addSource(headerSources, src, 1);
      if (FAILED_CALL_STATUSES.has(c.status) || c.processing_status === "failed") {
        cell.failedCalls += 1;
      }
      totalCount += 1;
    }
  } else if (metric === "checkins") {
    const seenUpdateIds = new Set<number>();
    for (const u of updates) {
      const stamp = parseOperationalTimestamp(u.created_at);
      if (!stamp || !isDateInRange(stamp.dateStr, anchorDate, range)) continue;
      seenUpdateIds.add(u.id);
      const cell = cells[stamp.dayIndex][stamp.hour];
      const src = normalizeSource(u.call_source);
      cell.count += 1;
      addSource(cell.sources, src, 1);
      addSource(headerSources, src, 1);
      totalCount += 1;
    }
    for (const ev of timeline) {
      if (ev.update_id != null && seenUpdateIds.has(ev.update_id)) continue;
      const stamp = parseOperationalTimestamp(ev.at);
      if (!stamp || !isDateInRange(stamp.dateStr, anchorDate, range)) continue;
      const cell = cells[stamp.dayIndex][stamp.hour];
      const src = normalizeSource(ev.source);
      cell.count += 1;
      addSource(cell.sources, src, 1);
      addSource(headerSources, src, 1);
      totalCount += 1;
    }
  } else if (metric === "blockers") {
    for (const u of updates) {
      const blockerCount = Array.isArray(u.blockers) ? u.blockers.length : 0;
      if (blockerCount === 0) continue;
      const stamp = parseOperationalTimestamp(u.created_at);
      if (!stamp || !isDateInRange(stamp.dateStr, anchorDate, range)) continue;
      const cell = cells[stamp.dayIndex][stamp.hour];
      const src = normalizeSource(u.call_source);
      cell.count += blockerCount;
      addSource(cell.sources, src, blockerCount);
      addSource(headerSources, src, blockerCount);
      totalCount += blockerCount;
    }
  } else if (metric === "windows") {
    // Calling windows strictly respect consent and (for Today) skipping_today.
    const eligibleEmployees = employees.filter(
      (e) => e.consent && (range !== "today" || !e.skipping_today)
    );
    const targetDays = range === "today" ? [activeDayIndex] : [0, 1, 2, 3, 4];

    for (const emp of eligibleEmployees) {
      const hours = callingWindowHoursIST(emp, anchorDate);
      for (const d of targetDays) {
        for (const h of hours) {
          cells[d][h].count += 1;
          totalCount += 1;
        }
      }
    }

    // Still surface operational call source counts in the header so simulated/seeded
    // traffic is never hidden when inspecting calling windows.
    for (const c of calls) {
      const stamp = parseOperationalTimestamp(c.created_at);
      if (!stamp || !isDateInRange(stamp.dateStr, anchorDate, range)) continue;
      addSource(headerSources, normalizeSource(c.source), 1);
    }
  }

  let maxCount = 0;
  for (const row of cells) {
    for (const cell of row) {
      if (cell.count > maxCount) maxCount = cell.count;
    }
  }

  const { legend, classify } = buildLegendAndClassifier(maxCount);
  for (const row of cells) {
    for (const cell of row) {
      cell.level = classify(cell.count);
    }
  }

  const consentedCount = employees.filter(
    (e) => e.consent && (range !== "today" || !e.skipping_today)
  ).length;

  return {
    metric,
    range,
    cells,
    totalCount,
    sources: headerSources,
    maxCount,
    legend,
    activeDayIndex,
    consentedCount,
  };
}

export function formatSourceBreakdown(sources: SourceCounts): string {
  const parts: string[] = [];
  if (sources.live > 0) parts.push(`${sources.live} live`);
  if (sources.simulated > 0) parts.push(`${sources.simulated} simulated`);
  if (sources.seed > 0) parts.push(`${sources.seed} seeded`);
  if (parts.length === 0) return "0 live, 0 simulated, 0 seeded";
  return parts.join(", ");
}

export function formatCellSummary(cell: HeatmapCell, metric: HeatmapMetric): string {
  const hourStr = String(cell.hour).padStart(2, "0");
  const prefix = `${cell.dayLabel} ${hourStr}:00 IST`;

  if (metric === "windows") {
    const noun = cell.count === 1 ? "eligible window" : "eligible windows";
    return `${prefix} · ${cell.count} ${noun} (consented)`;
  }

  if (metric === "calls") {
    const noun = cell.count === 1 ? "call" : "calls";
    const src = cell.count > 0 ? ` (${formatSourceBreakdown(cell.sources)})` : " (0 live, 0 simulated, 0 seeded)";
    const blockerNoun = cell.blockers === 1 ? "blocker" : "blockers";
    const failedSuffix = cell.failedCalls > 0 ? ` · ${cell.failedCalls} failed` : "";
    return `${prefix} · ${cell.count} ${noun}${src} · ${cell.blockers} ${blockerNoun}${failedSuffix}`;
  }

  if (metric === "checkins") {
    const noun = cell.count === 1 ? "check-in" : "check-ins";
    const src = cell.count > 0 ? ` (${formatSourceBreakdown(cell.sources)})` : " (0 live, 0 simulated, 0 seeded)";
    return `${prefix} · ${cell.count} ${noun}${src}`;
  }

  const noun = cell.count === 1 ? "blocker" : "blockers";
  const src = cell.count > 0 ? ` (${formatSourceBreakdown(cell.sources)})` : " (0 live, 0 simulated, 0 seeded)";
  return `${prefix} · ${cell.count} ${noun}${src}`;
}
