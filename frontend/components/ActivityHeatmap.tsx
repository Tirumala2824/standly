"use client";

import { useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import {
  DAY_LABELS,
  HOURS,
  buildHeatmapData,
  formatCellSummary,
  type DensityLevel,
  type HeatmapMetric,
  type HeatmapRange,
} from "@/lib/heatmap";
import type { CallRecord, Employee, TimelineEvent, UpdateRow } from "@/lib/types";
import styles from "./ActivityHeatmap.module.css";

const METRICS: { id: HeatmapMetric; label: string }[] = [
  { id: "calls", label: "Calls" },
  { id: "checkins", label: "Check-ins" },
  { id: "blockers", label: "Blockers" },
  { id: "windows", label: "Calling windows" },
];

const RANGES: { id: HeatmapRange; label: string }[] = [
  { id: "today", label: "Today" },
  { id: "week", label: "Week" },
  { id: "month", label: "Month" },
];

const LEVEL_CLASS: Record<DensityLevel, string> = {
  0: styles.v0,
  1: styles.v1,
  2: styles.v2,
  3: styles.v3,
  4: styles.v4,
  5: styles.v5,
};

type Props = {
  calls: CallRecord[];
  updates: UpdateRow[];
  timeline: TimelineEvent[];
  employees: Employee[];
  anchorDate: string;
  title?: string;
  defaultMetric?: HeatmapMetric;
  defaultRange?: HeatmapRange;
};

export default function ActivityHeatmap({
  calls,
  updates,
  timeline,
  employees,
  anchorDate,
  title = "24x7 standup activity",
  defaultMetric = "calls",
  defaultRange = "week",
}: Props) {
  const headingId = useId();
  const gridId = useId();
  const tooltipId = useId();
  const [metric, setMetric] = useState<HeatmapMetric>(defaultMetric);
  const [range, setRange] = useState<HeatmapRange>(defaultRange);
  const [hoveredCell, setHoveredCell] = useState<{ day: number; hour: number } | null>(null);
  const [focusedCell, setFocusedCell] = useState<{ day: number; hour: number } | null>(null);
  const [rovingCell, setRovingCell] = useState<{ day: number; hour: number }>({ day: 0, hour: 10 });

  const cellRefs = useRef<(HTMLButtonElement | null)[][]>(
    Array.from({ length: DAY_LABELS.length }, () => Array<HTMLButtonElement | null>(HOURS.length).fill(null))
  );

  const data = useMemo(
    () =>
      buildHeatmapData({
        calls,
        updates,
        timeline,
        employees,
        anchorDate,
        metric,
        range,
      }),
    [calls, updates, timeline, employees, anchorDate, metric, range]
  );

  const activeCell = hoveredCell ?? focusedCell;
  const activeDay = activeCell ? activeCell.day : data.activeDayIndex;
  const activeHour = activeCell ? activeCell.hour : null;

  function focusGridCell(day: number, hour: number) {
    const clampedDay = Math.max(0, Math.min(DAY_LABELS.length - 1, day));
    const clampedHour = Math.max(0, Math.min(HOURS.length - 1, hour));
    setRovingCell({ day: clampedDay, hour: clampedHour });
    setFocusedCell({ day: clampedDay, hour: clampedHour });
    cellRefs.current[clampedDay]?.[clampedHour]?.focus();
  }

  function handleCellKeyDown(e: KeyboardEvent<HTMLButtonElement>, day: number, hour: number) {
    switch (e.key) {
      case "ArrowRight":
        e.preventDefault();
        focusGridCell(day, hour + 1);
        break;
      case "ArrowLeft":
        e.preventDefault();
        focusGridCell(day, hour - 1);
        break;
      case "ArrowDown":
        e.preventDefault();
        focusGridCell(day + 1, hour);
        break;
      case "ArrowUp":
        e.preventDefault();
        focusGridCell(day - 1, hour);
        break;
      case "Home":
        e.preventDefault();
        focusGridCell(day, 0);
        break;
      case "End":
        e.preventDefault();
        focusGridCell(day, HOURS.length - 1);
        break;
      case "Escape":
        setHoveredCell(null);
        setFocusedCell(null);
        break;
      default:
        break;
    }
  }

  const activeCellData = activeCell ? data.cells[activeCell.day]?.[activeCell.hour] ?? null : null;
  const activeSummary = activeCellData ? formatCellSummary(activeCellData, metric) : null;

  return (
    <section className={styles.card} aria-labelledby={headingId} data-testid="activity-heatmap">
      <div className={styles.header}>
        <div className={styles.titleGroup}>
          <h2 id={headingId} className={styles.title}>
            {title}
          </h2>
          <span
            className={styles.sourcePill}
            aria-label={`Data sources: ${data.sources.live} live, ${data.sources.simulated} simulated, ${data.sources.seed} seeded`}
          >
            {data.sources.live} live · {data.sources.simulated} simulated · {data.sources.seed} seeded
          </span>
        </div>

        <div className={styles.controls}>
          <div className={styles.metricTabs} role="tablist" aria-label="Activity metric">
            {METRICS.map((m) => {
              const selected = metric === m.id;
              return (
                <button
                  key={m.id}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  aria-controls={gridId}
                  className={`${styles.metricTab}${selected ? ` ${styles.metricTabActive}` : ""}`}
                  onClick={() => setMetric(m.id)}
                >
                  {m.label}
                </button>
              );
            })}
          </div>

          <div className={styles.rangeGroup} role="group" aria-label="Time range">
            {RANGES.map((r) => {
              const pressed = range === r.id;
              return (
                <button
                  key={r.id}
                  type="button"
                  aria-pressed={pressed}
                  className={`${styles.rangeBtn}${pressed ? ` ${styles.rangeBtnActive}` : ""}`}
                  onClick={() => setRange(r.id)}
                >
                  {r.label}
                </button>
              );
            })}
          </div>
        </div>
      </div>

      <div
        id={gridId}
        className={styles.matrixScroll}
        onMouseLeave={() => setHoveredCell(null)}
      >
        <div className={styles.matrixInner} role="grid" aria-label={`${title} matrix by day and hour (IST)`}>
          <div className={styles.hourRow} role="row">
            <div role="columnheader" aria-label="Day" />
            {HOURS.map((h) => {
              const hourStr = String(h).padStart(2, "0");
              const isHighlighted = activeHour === h;
              return (
                <div
                  key={h}
                  role="columnheader"
                  className={`${styles.hourLabel}${isHighlighted ? ` ${styles.hourLabelActive}` : ""}`}
                >
                  {hourStr}
                </div>
              );
            })}
          </div>

          <div className={styles.gridRows} role="rowgroup">
            {data.cells.map((row, dayIdx) => {
              const dayLabel = DAY_LABELS[dayIdx];
              const isDayHighlighted = activeDay === dayIdx;
              return (
                <div key={dayLabel} className={styles.dayRow} role="row">
                  <div
                    role="rowheader"
                    className={`${styles.dayLabel}${isDayHighlighted ? ` ${styles.dayLabelActive}` : ""}`}
                  >
                    {dayLabel}
                  </div>
                  {row.map((cell) => {
                    const isHoveredOrFocused =
                      activeCell?.day === cell.dayIndex && activeCell?.hour === cell.hour;
                    const isRoving = rovingCell.day === cell.dayIndex && rovingCell.hour === cell.hour;
                    const summary = formatCellSummary(cell, metric);
                    const tooltipAlignClass =
                      cell.hour <= 3
                        ? ` ${styles.tooltipLeft}`
                        : cell.hour >= 20
                          ? ` ${styles.tooltipRight}`
                          : "";

                    return (
                      <div key={cell.hour} className={styles.cellWrap} role="gridcell">
                        <button
                          ref={(el) => {
                            cellRefs.current[cell.dayIndex][cell.hour] = el;
                          }}
                          type="button"
                          tabIndex={isRoving ? 0 : -1}
                          className={`${styles.cell}${isHoveredOrFocused ? ` ${styles.cellActive}` : ""}`}
                          aria-label={summary}
                          aria-describedby={isHoveredOrFocused ? tooltipId : undefined}
                          onMouseEnter={() => setHoveredCell({ day: cell.dayIndex, hour: cell.hour })}
                          onFocus={() => {
                            setRovingCell({ day: cell.dayIndex, hour: cell.hour });
                            setFocusedCell({ day: cell.dayIndex, hour: cell.hour });
                          }}
                          onBlur={() => {
                            setFocusedCell((prev) =>
                              prev && prev.day === cell.dayIndex && prev.hour === cell.hour ? null : prev
                            );
                          }}
                          onKeyDown={(e) => handleCellKeyDown(e, cell.dayIndex, cell.hour)}
                        >
                          <span className={`${styles.cellFill} ${LEVEL_CLASS[cell.level]}`} aria-hidden="true" />
                        </button>
                        {isHoveredOrFocused ? (
                          <div
                            id={tooltipId}
                            role="tooltip"
                            className={`${styles.tooltip}${tooltipAlignClass}`}
                          >
                            {summary}
                          </div>
                        ) : null}
                      </div>
                    );
                  })}
                </div>
              );
            })}
          </div>
        </div>
      </div>

      <div className={styles.footer}>
        <span className={styles.footerNote} aria-live="polite" aria-atomic="true">
          {activeSummary
            ? activeSummary
            : metric === "windows"
              ? `${data.consentedCount} consented engineer${data.consentedCount === 1 ? "" : "s"} · IST (UTC+5:30)`
              : `${data.totalCount} total in ${range === "today" ? "selected day" : range === "week" ? "7-day window" : "30-day window"} · IST (UTC+5:30)`}
        </span>

        <div className={styles.legend} aria-label="Activity density legend">
          <span className={styles.legendLabel}>Activity density:</span>
          {data.legend.map((step) => (
            <div key={step.level} className={styles.legendItem}>
              <span className={`${styles.swatch} ${LEVEL_CLASS[step.level]}`} aria-hidden="true" />
              <span className={styles.legendText}>{step.label}</span>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
