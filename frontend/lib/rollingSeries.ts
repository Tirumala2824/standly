import { formatDayMonth } from "./brief";
import type { CallRecord, TimelineEvent } from "./types";

export type SeriesSegmentDef = {
  key: string;
  label: string;
  colorVar: string;
};

export type RollingBucket = {
  /** Chronological sort key (e.g. "2026-12-18T09" or "2026-12-18"). */
  key: string;
  /** Short axis label (e.g. "09:00" or "18 Dec"). */
  label: string;
  /** Exact counts keyed by SeriesSegmentDef.key. */
  counts: Record<string, number>;
  /** Total records in this bucket. */
  total: number;
  /** Mean duration in seconds across records with valid duration_seconds, or null. */
  avgDurationSeconds: number | null;
};

export type RollingSeriesData = {
  buckets: RollingBucket[];
  segments: SeriesSegmentDef[];
  totalRecords: number;
  granularity: "hour" | "day";
  hasDurationSeries: boolean;
  overallAvgDurationSeconds: number | null;
};

const FAILED_CALL_STATUSES = new Set([
  "failed",
  "no_answer",
  "busy",
  "no_response",
  "cancelled",
]);

export const TIMELINE_SEGMENTS: SeriesSegmentDef[] = [
  { key: "update", label: "Updates", colorVar: "var(--ink)" },
  { key: "commitment", label: "Commitments", colorVar: "var(--warn-text)" },
  { key: "promise", label: "Promises", colorVar: "var(--pos-text)" },
];

export const CALL_SEGMENTS_BASE: SeriesSegmentDef[] = [
  { key: "completed", label: "Completed", colorVar: "var(--ink)" },
  { key: "failed", label: "Failed", colorVar: "var(--neg)" },
];

const CALL_SEGMENT_OTHER: SeriesSegmentDef = {
  key: "other",
  label: "Active",
  colorVar: "var(--ink-2)",
};

type ParsedStamp = {
  dayKey: string;
  hourKey: string | null;
  hourLabel: string | null;
};

/**
 * Extracts calendar day and hour directly from ISO / SQLite timestamps
 * ("2026-12-18T09:15:00Z" or "2026-12-18 09:15:00") without timezone drift.
 */
function parseTimestamp(raw: string | null | undefined): ParsedStamp | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  const full = /^(\d{4}-\d{2}-\d{2})[T ](\d{2})/.exec(trimmed);
  if (full) {
    return {
      dayKey: full[1],
      hourKey: `${full[1]}T${full[2]}`,
      hourLabel: `${full[2]}:00`,
    };
  }
  const dateOnly = /^(\d{4}-\d{2}-\d{2})$/.exec(trimmed);
  if (dateOnly) {
    return {
      dayKey: dateOnly[1],
      hourKey: null,
      hourLabel: null,
    };
  }
  const parsed = new Date(trimmed);
  if (Number.isNaN(parsed.getTime())) return null;
  const iso = parsed.toISOString();
  return {
    dayKey: iso.slice(0, 10),
    hourKey: iso.slice(0, 13),
    hourLabel: `${iso.slice(11, 13)}:00`,
  };
}

/**
 * Buckets existing TimelineEvent records by hour (using `at`) and `type`.
 * Never fabricates missing hours or synthetic baseline points.
 */
export function bucketTimelineEvents(events: TimelineEvent[]): RollingSeriesData {
  const map = new Map<string, RollingBucket>();
  let totalRecords = 0;
  let sawHour = false;

  for (const ev of events) {
    const stamp = parseTimestamp(ev.at);
    if (!stamp) continue;
    const key = stamp.hourKey ?? stamp.dayKey;
    const label = stamp.hourLabel ?? formatDayMonth(stamp.dayKey);
    if (stamp.hourKey) sawHour = true;

    let bucket = map.get(key);
    if (!bucket) {
      bucket = {
        key,
        label,
        counts: { update: 0, commitment: 0, promise: 0 },
        total: 0,
        avgDurationSeconds: null,
      };
      map.set(key, bucket);
    }

    const typeKey = ev.type === "commitment" || ev.type === "promise" ? ev.type : "update";
    bucket.counts[typeKey] = (bucket.counts[typeKey] ?? 0) + 1;
    bucket.total += 1;
    totalRecords += 1;
  }

  const buckets = Array.from(map.values()).sort((a, b) => a.key.localeCompare(b.key));
  return {
    buckets,
    segments: TIMELINE_SEGMENTS,
    totalRecords,
    granularity: sawHour ? "hour" : "day",
    hasDurationSeries: false,
    overallAvgDurationSeconds: null,
  };
}

function classifyCall(call: CallRecord): "completed" | "failed" | "other" {
  if (call.processing_status === "failed" || FAILED_CALL_STATUSES.has(call.status)) {
    return "failed";
  }
  if (call.status === "completed") {
    return "completed";
  }
  return "other";
}

/**
 * Buckets existing filtered CallRecord rows using `created_at` (with `call_date` fallback),
 * `status`, `processing_status`, and `duration_seconds`.
 * Never fabricates missing intervals or synthetic baseline points.
 */
export function bucketCallRecords(calls: CallRecord[]): RollingSeriesData {
  const parsed = calls
    .map((call) => ({
      call,
      created: parseTimestamp(call.created_at),
      callDay: parseTimestamp(call.call_date),
    }))
    .filter((entry) => entry.created !== null || entry.callDay !== null);

  const createdDays = new Set<string>();
  const createdHours = new Set<string>();
  const callDates = new Set<string>();

  for (const entry of parsed) {
    if (entry.created) {
      createdDays.add(entry.created.dayKey);
      if (entry.created.hourKey) createdHours.add(entry.created.hourKey);
    }
    if (entry.callDay) {
      callDates.add(entry.callDay.dayKey);
    }
  }

  let mode: "created_day" | "created_hour" | "call_date";
  if (createdDays.size >= 2) {
    mode = "created_day";
  } else if (createdHours.size >= 2) {
    mode = "created_hour";
  } else if (callDates.size >= 2) {
    mode = "call_date";
  } else {
    mode = createdHours.size > 0 ? "created_hour" : "call_date";
  }

  type Acc = {
    bucket: RollingBucket;
    durationSum: number;
    durationCount: number;
  };

  const map = new Map<string, Acc>();
  let totalRecords = 0;
  let totalDurationSum = 0;
  let totalDurationCount = 0;
  let hasOther = false;

  for (const { call, created, callDay } of parsed) {
    let key: string | null = null;
    let label: string | null = null;

    if (mode === "created_day") {
      const dayKey = created?.dayKey ?? callDay?.dayKey ?? null;
      if (dayKey) {
        key = dayKey;
        label = formatDayMonth(dayKey);
      }
    } else if (mode === "created_hour") {
      if (created?.hourKey && created.hourLabel) {
        key = created.hourKey;
        label = created.hourLabel;
      } else {
        const dayKey = created?.dayKey ?? callDay?.dayKey ?? null;
        if (dayKey) {
          key = dayKey;
          label = formatDayMonth(dayKey);
        }
      }
    } else {
      const dayKey = callDay?.dayKey ?? created?.dayKey ?? null;
      if (dayKey) {
        key = dayKey;
        label = formatDayMonth(dayKey);
      }
    }

    if (!key || !label) continue;

    let acc = map.get(key);
    if (!acc) {
      acc = {
        bucket: {
          key,
          label,
          counts: { completed: 0, failed: 0, other: 0 },
          total: 0,
          avgDurationSeconds: null,
        },
        durationSum: 0,
        durationCount: 0,
      };
      map.set(key, acc);
    }

    const kind = classifyCall(call);
    if (kind === "other") hasOther = true;
    acc.bucket.counts[kind] = (acc.bucket.counts[kind] ?? 0) + 1;
    acc.bucket.total += 1;
    totalRecords += 1;

    if (
      typeof call.duration_seconds === "number" &&
      Number.isFinite(call.duration_seconds) &&
      call.duration_seconds >= 0
    ) {
      acc.durationSum += call.duration_seconds;
      acc.durationCount += 1;
      totalDurationSum += call.duration_seconds;
      totalDurationCount += 1;
    }
  }

  const buckets = Array.from(map.values())
    .sort((a, b) => a.bucket.key.localeCompare(b.bucket.key))
    .map((acc) => ({
      ...acc.bucket,
      avgDurationSeconds:
        acc.durationCount > 0 ? Math.round(acc.durationSum / acc.durationCount) : null,
    }));

  const durationBucketsCount = buckets.filter((b) => b.avgDurationSeconds !== null).length;

  return {
    buckets,
    segments: hasOther ? [...CALL_SEGMENTS_BASE, CALL_SEGMENT_OTHER] : CALL_SEGMENTS_BASE,
    totalRecords,
    granularity: mode === "created_hour" ? "hour" : "day",
    hasDurationSeries: durationBucketsCount >= 2,
    overallAvgDurationSeconds:
      totalDurationCount > 0 ? Math.round(totalDurationSum / totalDurationCount) : null,
  };
}

/**
 * Builds a concise, screen-reader-friendly aria-label summarizing the bucket window,
 * total records, peak bucket, and failure or breakdown counts.
 */
export function buildRollingAriaLabel(
  title: string,
  unitLabel: string,
  series: RollingSeriesData,
): string {
  if (series.buckets.length === 0) {
    return `${title}: no timestamped ${unitLabel} available.`;
  }
  const first = series.buckets[0];
  const last = series.buckets[series.buckets.length - 1];
  const peak = series.buckets.reduce((best, cur) => (cur.total > best.total ? cur : best), first);

  const segmentTotals = series.segments
    .map((seg) => {
      const sum = series.buckets.reduce((acc, b) => acc + (b.counts[seg.key] ?? 0), 0);
      return `${sum} ${seg.label.toLowerCase()}`;
    })
    .join(", ");

  const durationSummary =
    series.hasDurationSeries && series.overallAvgDurationSeconds !== null
      ? `, average duration ${series.overallAvgDurationSeconds}s`
      : "";

  return `${title} from ${first.label} to ${last.label} across ${series.buckets.length} ${series.granularity} buckets: ${series.totalRecords} ${unitLabel} total (${segmentTotals}), peak ${peak.total} in ${peak.label}${durationSummary}.`;
}
