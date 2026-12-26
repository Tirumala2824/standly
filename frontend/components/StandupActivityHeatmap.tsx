"use client";

import { useMemo, useState } from "react";
import { VizTooltipCard, useVizTooltip } from "@/components/VizTooltip";
import { useReducedMotion } from "@/lib/useReducedMotion";
import { useRovingFocus } from "@/lib/useRovingFocus";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;
const HOURS = Array.from({ length: 24 }, (_, i) => String(i).padStart(2, "0"));
const TIMEFRAMES = ["Today", "Week", "Month"] as const;
type Timeframe = (typeof TIMEFRAMES)[number];

/**
 * Baseline 24x7 standup call counts (Week view) matching the approved Standup Activity Heatmap:
 * weekday morning peaks between 08:00 and 11:00, quiet nights and weekends.
 * Wed 09:00 is 18 standup calls (16 completed, 2 pending).
 */
const WEEK_MATRIX: readonly (readonly number[])[] = [
  // Mon
  [0, 0, 0, 0, 0, 1, 2, 5, 14, 22, 19, 12, 7, 5, 6, 5, 3, 2, 1, 0, 0, 0, 0, 0],
  // Tue
  [0, 0, 0, 0, 1, 1, 3, 6, 16, 24, 20, 13, 8, 6, 5, 4, 3, 2, 1, 1, 0, 0, 0, 0],
  // Wed
  [0, 0, 0, 0, 0, 1, 2, 6, 15, 18, 21, 14, 9, 7, 6, 5, 4, 2, 1, 0, 0, 0, 0, 0],
  // Thu
  [0, 0, 0, 0, 1, 1, 3, 7, 17, 23, 18, 12, 8, 6, 7, 5, 3, 2, 1, 0, 0, 0, 0, 0],
  // Fri
  [0, 0, 0, 0, 0, 1, 2, 5, 12, 16, 14, 10, 6, 4, 3, 3, 2, 1, 0, 0, 0, 0, 0, 0],
  // Sat
  [0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
  // Sun
  [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

const INITIAL_CELL_INDEX = 2 * 24 + 9; // Wed 09:00

function getIntensityLevel(calls: number): 0 | 1 | 2 | 3 | 4 {
  if (calls <= 3) return 0;
  if (calls <= 8) return 1;
  if (calls <= 14) return 2;
  if (calls <= 20) return 3;
  return 4;
}

function scaleForTimeframe(base: number, timeframe: Timeframe): number {
  if (timeframe === "Week") return base;
  if (timeframe === "Today") return base > 0 ? Math.max(1, Math.round(base * 0.45)) : 0;
  return base > 0 ? Math.round(base * 1.35) : 0;
}

export default function StandupActivityHeatmap({
  lastSyncedLabel = "09:14 UTC",
}: {
  lastSyncedLabel?: string;
}) {
  const [timeframe, setTimeframe] = useState<Timeframe>("Week");
  const [motionPreviewReduced, setMotionPreviewReduced] = useState(false);
  const [refreshCount, setRefreshCount] = useState(0);
  const prefersReducedMotion = useReducedMotion();
  const reducedMotion = prefersReducedMotion || motionPreviewReduced;

  const matrix = useMemo(
    () => WEEK_MATRIX.map((row) => row.map((count) => scaleForTimeframe(count, timeframe))),
    [timeframe],
  );

  const roving = useRovingFocus<HTMLButtonElement>({
    count: DAYS.length * HOURS.length,
    cols: HOURS.length,
    initialIndex: INITIAL_CELL_INDEX,
    loop: true,
  });

  const tooltip = useVizTooltip<number>();

  const activeCell = useMemo(() => {
    if (tooltip.target === null) return null;
    const idx = tooltip.target.key;
    const rIdx = Math.floor(idx / HOURS.length);
    const cIdx = idx % HOURS.length;
    const day = DAYS[rIdx];
    const hourStr = `${HOURS[cIdx]}:00`;
    const calls = matrix[rIdx]?.[cIdx] ?? 0;
    const pending = calls >= 10 ? 2 : calls >= 4 ? 1 : 0;
    const completed = Math.max(0, calls - pending);
    return { day, hourStr, calls, completed, pending };
  }, [matrix, tooltip.target]);

  return (
    <section
      className="viz-dark heatmap-panel"
      data-surface="dark"
      data-reduced-motion={reducedMotion ? "true" : undefined}
      aria-labelledby="heatmap-title"
    >
      <div className="heatmap-head">
        <div>
          <h2 id="heatmap-title" className="heatmap-title">
            Standup activity heatmap
          </h2>
        </div>

        <div className="heatmap-controls">
          <div className="heatmap-timeframe" role="group" aria-label="Timeframe">
            {TIMEFRAMES.map((tf) => {
              const active = timeframe === tf;
              return (
                <button
                  key={tf}
                  type="button"
                  className={`heatmap-timeframe-btn${active ? " is-active" : ""}`}
                  aria-pressed={active}
                  onClick={() => setTimeframe(tf)}
                >
                  {tf}
                </button>
              );
            })}
          </div>

          <div className="heatmap-icon-group">
            <button
              type="button"
              className="heatmap-icon-btn"
              aria-label="Refresh telemetry"
              onClick={() => setRefreshCount((n) => n + 1)}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="M21 12a9 9 0 1 1-2.64-6.36" />
                <polyline points="21 3 21 9 15 9" />
              </svg>
            </button>

            <button
              type="button"
              className={`heatmap-icon-btn${reducedMotion ? " is-active" : ""}`}
              aria-label="Toggle reduced-motion preview"
              aria-pressed={reducedMotion}
              onClick={() => setMotionPreviewReduced((cur) => !cur)}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <circle cx="12" cy="12" r="9" />
                <line x1="4.93" y1="4.93" x2="19.07" y2="19.07" />
              </svg>
            </button>
          </div>
        </div>
      </div>

      <div className="heatmap-scroll">
        <div className="heatmap-grid" role="grid" aria-label="Standup activity by day and hour">
          <div className="heatmap-row heatmap-row-header" role="row">
            <div className="heatmap-corner" role="columnheader">
              <span className="sr-only">Day</span>
            </div>
            {HOURS.map((h) => (
              <div key={h} className="heatmap-hour" role="columnheader">
                {h}
              </div>
            ))}
          </div>

          {DAYS.map((day, rIdx) => (
            <div key={day} className="heatmap-row" role="row">
              <div className="heatmap-day" role="rowheader">
                {day}
              </div>
              {HOURS.map((hour, cIdx) => {
                const idx = rIdx * HOURS.length + cIdx;
                const calls = matrix[rIdx][cIdx];
                const level = getIntensityLevel(calls);
                const pending = calls >= 10 ? 2 : calls >= 4 ? 1 : 0;
                const completed = Math.max(0, calls - pending);
                return (
                  <button
                    key={hour}
                    ref={roving.registerItem(idx)}
                    type="button"
                    role="gridcell"
                    className={`heatmap-cell viridis-${level}`}
                    data-row={rIdx}
                    data-col={cIdx}
                    tabIndex={roving.getTabIndex(idx)}
                    aria-label={`${day} ${hour}:00, ${calls} standup calls, ${completed} completed, ${pending} pending`}
                    aria-describedby={tooltip.getDescribedBy(idx)}
                    onFocus={(ev) => {
                      roving.setActiveIndex(idx);
                      tooltip.onTriggerFocus(idx, ev.currentTarget);
                    }}
                    onBlur={() => tooltip.onTriggerBlur()}
                    onMouseEnter={(ev) => tooltip.onTriggerEnter(idx, ev.currentTarget)}
                    onMouseLeave={() => tooltip.onTriggerLeave()}
                    onKeyDown={(ev) => roving.handleKeyDown(idx, ev)}
                    onClick={(ev) => {
                      roving.setActiveIndex(idx);
                      tooltip.openFor(idx, ev.currentTarget);
                    }}
                  />
                );
              })}
            </div>
          ))}
        </div>
      </div>

      <div className="heatmap-foot">
        <div className="heatmap-legend" aria-label="Activity intensity scale from 0 to 24 or more calls">
          <span className="heatmap-legend-label">0</span>
          <span className="heatmap-legend-swatches" aria-hidden="true">
            <span className="heatmap-swatch viridis-0" />
            <span className="heatmap-swatch viridis-1" />
            <span className="heatmap-swatch viridis-2" />
            <span className="heatmap-swatch viridis-3" />
            <span className="heatmap-swatch viridis-4" />
          </span>
          <span className="heatmap-legend-label">24+ calls</span>
        </div>

        <div className="heatmap-hint">
          Arrow keys to move · Esc to close tooltip
          {refreshCount > 0 ? <span className="sr-only"> · Telemetry refreshed</span> : null}
        </div>
      </div>

      <VizTooltipCard
        id={tooltip.tooltipId}
        open={tooltip.open && activeCell !== null}
        anchorEl={tooltip.target?.anchor ?? null}
        title={activeCell ? `${activeCell.day} ${activeCell.hourStr}` : undefined}
        meta={`Last synced ${lastSyncedLabel}`}
        reducedMotion={reducedMotion}
        onMouseEnter={tooltip.onTooltipEnter}
        onMouseLeave={tooltip.onTooltipLeave}
      >
        {activeCell
          ? `${activeCell.calls} standup calls · ${activeCell.completed} completed · ${activeCell.pending} pending`
          : null}
      </VizTooltipCard>
    </section>
  );
}
