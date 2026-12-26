"use client";

import { useMemo } from "react";
import {
  bucketCallRecords,
  bucketTimelineEvents,
  buildRollingAriaLabel,
  type RollingSeriesData,
} from "@/lib/rollingSeries";
import { useLiveSeriesStreamStub, type LiveStreamStatus } from "@/lib/useLiveSeriesStreamStub";
import type { CallRecord, TimelineEvent } from "@/lib/types";

const SVG_WIDTH = 640;
const SVG_HEIGHT = 76;
const PLOT_TOP = 8;
const PLOT_BOTTOM = 70;
const PLOT_HEIGHT = PLOT_BOTTOM - PLOT_TOP;

const STREAM_STATUS_LABEL: Record<LiveStreamStatus, string> = {
  standby: "Live feed: standby",
  connecting: "Live feed: connecting",
  live: "Live feed: live",
  error: "Live feed: paused",
};

function niceCeiling(value: number, step: number): number {
  if (value <= 0) return step;
  return Math.ceil(value / step) * step;
}

export type RollingSeriesStripProps = {
  title: string;
  unitLabel: string;
  series: RollingSeriesData;
  streamStatus?: LiveStreamStatus;
  /** "panel" renders a standalone card (Calls); "embedded" sits inside an existing panel (Today). */
  variant?: "panel" | "embedded";
  /** Heading tag level to preserve document heading order. */
  headingLevel?: "h2" | "h3";
  /** Show the Avg duration column in the sr-only data table (Calls). */
  includeDurationColumn?: boolean;
  emptyMessage?: string;
};

/**
 * Zero-dependency inline SVG rolling time-series strip.
 * Renders stacked time-bucketed bars, an optional average-duration polyline,
 * an explicit insufficient-data state when fewer than two distinct buckets exist,
 * and a paired visually-hidden semantic HTML table for screen readers.
 */
export function RollingSeriesStrip({
  title,
  unitLabel,
  series,
  streamStatus = "standby",
  variant = "panel",
  headingLevel = "h2",
  includeDurationColumn = false,
  emptyMessage = "Not enough timestamped records yet — at least two distinct time buckets are needed to plot a rolling trend.",
}: RollingSeriesStripProps) {
  const Heading = headingLevel;
  const hasEnoughBuckets = series.buckets.length >= 2;

  const ariaLabel = useMemo(
    () => buildRollingAriaLabel(title, unitLabel, series),
    [title, unitLabel, series],
  );

  const maxCount = useMemo(() => {
    const rawMax = Math.max(1, ...series.buckets.map((b) => b.total));
    if (rawMax <= 4) return rawMax;
    if (rawMax <= 10) return niceCeiling(rawMax, 2);
    return niceCeiling(rawMax, 5);
  }, [series.buckets]);

  const maxDuration = useMemo(() => {
    if (!series.hasDurationSeries) return 0;
    const rawMax = Math.max(
      1,
      ...series.buckets.map((b) => b.avgDurationSeconds ?? 0),
    );
    return niceCeiling(rawMax, 30);
  }, [series.buckets, series.hasDurationSeries]);

  const slotWidth = hasEnoughBuckets ? SVG_WIDTH / series.buckets.length : SVG_WIDTH;
  const barWidth = Math.min(28, Math.max(10, Math.floor(slotWidth * 0.42)));

  const durationPoints = useMemo(() => {
    if (!hasEnoughBuckets || !series.hasDurationSeries || maxDuration <= 0) return "";
    return series.buckets
      .map((bucket, idx) => {
        if (bucket.avgDurationSeconds === null) return null;
        const cx = slotWidth * idx + slotWidth / 2;
        const ratio = Math.min(1, bucket.avgDurationSeconds / maxDuration);
        const y = PLOT_BOTTOM - ratio * PLOT_HEIGHT;
        return `${cx.toFixed(1)},${y.toFixed(1)}`;
      })
      .filter((pt): pt is string => pt !== null)
      .join(" ");
  }, [hasEnoughBuckets, series.hasDurationSeries, series.buckets, maxDuration, slotWidth]);

  // Select evenly spaced X-axis labels when many buckets exist so labels never collide.
  const visibleLabelIndices = useMemo(() => {
    const n = series.buckets.length;
    if (n <= 7) return new Set(series.buckets.map((_, i) => i));
    const indices = new Set<number>([0, n - 1]);
    const step = (n - 1) / 6;
    for (let i = 1; i < 6; i++) {
      indices.add(Math.round(i * step));
    }
    return indices;
  }, [series.buckets]);

  const containerClass =
    variant === "panel" ? "panel rolling-strip rolling-strip--panel" : "rolling-strip rolling-strip--embedded";

  return (
    <section
      className={containerClass}
      aria-label={title}
      data-rolling-strip="true"
      data-bucket-count={series.buckets.length}
      data-stream-status={streamStatus}
    >
      <div className="rolling-strip-head">
        <div className="rolling-strip-title-group">
          <Heading className="rolling-strip-title">{title}</Heading>
          <span className="rolling-strip-feed">{STREAM_STATUS_LABEL[streamStatus]}</span>
        </div>
        {hasEnoughBuckets ? (
          <div className="rolling-strip-legend" aria-hidden="true">
            {series.segments.map((seg) => (
              <span key={seg.key} className="rolling-strip-legend-item">
                <span
                  className="rolling-strip-swatch"
                  style={{ background: seg.colorVar }}
                />
                {seg.label}
              </span>
            ))}
            {series.hasDurationSeries ? (
              <span className="rolling-strip-legend-item">
                <span className="rolling-strip-swatch-line" />
                Avg duration
              </span>
            ) : null}
          </div>
        ) : null}
      </div>

      {!hasEnoughBuckets ? (
        <div className="rolling-strip-empty" data-insufficient-data="true">
          {emptyMessage}
        </div>
      ) : (
        <>
          <div className="rolling-strip-body">
            <div className="rolling-strip-yaxis rolling-strip-yaxis--left" aria-hidden="true">
              <span>{maxCount}</span>
              <span>{Math.round(maxCount / 2)}</span>
              <span>0</span>
            </div>

            <div className="rolling-strip-plot">
              <svg
                className="rolling-strip-svg"
                viewBox={`0 0 ${SVG_WIDTH} ${SVG_HEIGHT}`}
                preserveAspectRatio="none"
                role="img"
                aria-label={ariaLabel}
              >
                <line
                  className="rolling-strip-grid"
                  x1={0}
                  x2={SVG_WIDTH}
                  y1={PLOT_TOP}
                  y2={PLOT_TOP}
                  strokeDasharray="2 2"
                />
                <line
                  className="rolling-strip-grid"
                  x1={0}
                  x2={SVG_WIDTH}
                  y1={PLOT_TOP + PLOT_HEIGHT / 2}
                  y2={PLOT_TOP + PLOT_HEIGHT / 2}
                  strokeDasharray="2 2"
                />
                <line
                  className="rolling-strip-baseline"
                  x1={0}
                  x2={SVG_WIDTH}
                  y1={PLOT_BOTTOM}
                  y2={PLOT_BOTTOM}
                />

                {series.buckets.map((bucket, idx) => {
                  const cx = slotWidth * idx + slotWidth / 2;
                  const x = cx - barWidth / 2;
                  let currentY = PLOT_BOTTOM;

                  return (
                    <g key={bucket.key}>
                      {series.segments.map((seg) => {
                        const count = bucket.counts[seg.key] ?? 0;
                        if (count <= 0) return null;
                        const rawH = (count / maxCount) * PLOT_HEIGHT;
                        const h = Math.max(2, Math.min(rawH, currentY - PLOT_TOP));
                        currentY -= h;
                        return (
                          <rect
                            key={seg.key}
                            className="rolling-strip-bar"
                            x={x}
                            y={currentY}
                            width={barWidth}
                            height={h}
                            rx={1}
                            fill={seg.colorVar}
                          />
                        );
                      })}
                    </g>
                  );
                })}

                {series.hasDurationSeries && durationPoints ? (
                  <polyline
                    className="rolling-strip-line"
                    fill="none"
                    points={durationPoints}
                    stroke="var(--warn-text)"
                    strokeWidth={2}
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                ) : null}
              </svg>

              <div
                className="rolling-strip-xaxis"
                style={{ gridTemplateColumns: `repeat(${series.buckets.length}, minmax(0, 1fr))` }}
                aria-hidden="true"
              >
                {series.buckets.map((bucket, idx) => (
                  <span key={bucket.key} className="rolling-strip-xlabel">
                    {visibleLabelIndices.has(idx) ? bucket.label : ""}
                  </span>
                ))}
              </div>
            </div>

            {series.hasDurationSeries ? (
              <div className="rolling-strip-yaxis rolling-strip-yaxis--right" aria-hidden="true">
                <span>{maxDuration}s</span>
                <span>{Math.round(maxDuration / 2)}s</span>
                <span>0s</span>
              </div>
            ) : null}
          </div>

          <div
            className="table-scroll sr-only"
            tabIndex={0}
            role="region"
            aria-label={`${title} data by ${series.granularity}`}
          >
            <table className="sr-only">
              <caption>{title} data by {series.granularity}</caption>
              <thead>
                <tr>
                  <th scope="col">{series.granularity === "hour" ? "Hour" : "Day"}</th>
                  {series.segments.map((seg) => (
                    <th key={seg.key} scope="col">{seg.label}</th>
                  ))}
                  <th scope="col">Total</th>
                  {includeDurationColumn ? <th scope="col">Avg duration</th> : null}
                </tr>
              </thead>
              <tbody>
                {series.buckets.map((bucket) => (
                  <tr key={bucket.key}>
                    <th scope="row">{bucket.label}</th>
                    {series.segments.map((seg) => (
                      <td key={seg.key}>{bucket.counts[seg.key] ?? 0}</td>
                    ))}
                    <td>{bucket.total}</td>
                    {includeDurationColumn ? (
                      <td>
                        {bucket.avgDurationSeconds !== null
                          ? `${bucket.avgDurationSeconds}s`
                          : "—"}
                      </td>
                    ) : null}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
    </section>
  );
}

/**
 * Today (`/`) timeline rolling cadence strip.
 * Buckets already-fetched `TimelineEvent[]` records by hour and type (`update`, `commitment`, `promise`).
 */
export function TimelineRollingStrip({ events }: { events: TimelineEvent[] }) {
  const { items, status } = useLiveSeriesStreamStub<TimelineEvent>({
    initialItems: events,
    streamUrl: "/api/timeline/stream",
    enabled: false,
  });

  const series = useMemo(() => bucketTimelineEvents(items), [items]);

  return (
    <RollingSeriesStrip
      title="Hourly cadence"
      unitLabel="events"
      series={series}
      streamStatus={status}
      variant="embedded"
      headingLevel="h3"
      emptyMessage="Not enough timestamped events yet — at least two distinct hour buckets are needed to plot standup cadence."
    />
  );
}

/**
 * Calls (`/calls`) rolling activity strip.
 * Buckets already-fetched filtered `CallRecord[]` rows by time, completion/failure status, and average duration.
 */
export function CallsRollingStrip({
  calls,
  activeSource,
}: {
  calls: CallRecord[];
  activeSource?: string;
}) {
  const { items, status } = useLiveSeriesStreamStub<CallRecord>({
    initialItems: calls,
    streamUrl: "/api/calls/stream",
    enabled: false,
  });

  const series = useMemo(() => bucketCallRecords(items), [items]);
  const filterNote =
    activeSource && activeSource !== "all" ? ` for ${activeSource} calls` : "";

  return (
    <RollingSeriesStrip
      title="Rolling call activity"
      unitLabel="calls"
      series={series}
      streamStatus={status}
      variant="panel"
      headingLevel="h2"
      includeDurationColumn
      emptyMessage={`Not enough timestamped call records${filterNote} yet — at least two distinct time buckets are needed to plot a rolling trend.`}
    />
  );
}

export default RollingSeriesStrip;
