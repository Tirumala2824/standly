"use client";

import { useId, useMemo, useRef, useState } from "react";
import { formatRegionLabel } from "@/lib/regions";
import type { RegionalActivityBucket, RegionalActivitySummary } from "@/lib/types";

type MetricKey = "updates" | "blockers" | "team";

type ViridisStep = {
  bg: string;
  fg: string;
  subFg: string;
  border: string;
  label: string;
};

/**
 * Five-step perceptually uniform Viridis ramp.
 * Colorblind-safe (no red-green encoding) and paired with WCAG AA (>= 4.5:1) text tokens.
 */
const VIRIDIS_STEPS: readonly ViridisStep[] = [
  { bg: "#440154", fg: "#f8fafc", subFg: "#e2e8f0", border: "rgba(248, 250, 252, 0.24)", label: "Lowest" },
  { bg: "#3b528b", fg: "#f8fafc", subFg: "#e2e8f0", border: "rgba(248, 250, 252, 0.26)", label: "Low" },
  { bg: "#21918c", fg: "#0f172a", subFg: "#0f172a", border: "rgba(15, 23, 42, 0.30)", label: "Moderate" },
  { bg: "#5ec962", fg: "#0f172a", subFg: "#0f172a", border: "rgba(15, 23, 42, 0.30)", label: "High" },
  { bg: "#fde725", fg: "#0f172a", subFg: "#0f172a", border: "rgba(15, 23, 42, 0.36)", label: "Highest" },
] as const;

const METRICS: readonly { key: MetricKey; label: string; unit: string }[] = [
  { key: "updates", label: "Standup updates", unit: "updates today" },
  { key: "blockers", label: "Active blockers", unit: "active blockers" },
  { key: "team", label: "Team size", unit: "engineers" },
] as const;

function metricValue(bucket: RegionalActivityBucket, metric: MetricKey): number {
  switch (metric) {
    case "updates":
      return bucket.updates_today;
    case "blockers":
      return bucket.active_blockers;
    case "team":
      return bucket.employee_count;
  }
}

function stepIndexFor(value: number, min: number, max: number): number {
  if (max <= min) {
    return value > 0 ? 2 : 0;
  }
  const ratio = (value - min) / (max - min);
  return Math.max(0, Math.min(VIRIDIS_STEPS.length - 1, Math.round(ratio * (VIRIDIS_STEPS.length - 1))));
}

export default function RegionalChoropleth({
  summary,
  heading = "Regional standup activity",
}: {
  summary: RegionalActivitySummary | null | undefined;
  heading?: string;
}) {
  const headingId = useId();
  const tooltipId = useId();
  const [metric, setMetric] = useState<MetricKey>("updates");
  const [activeCode, setActiveCode] = useState<string | null>(null);
  const cellRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const regions = useMemo(() => summary?.regions ?? [], [summary]);

  const { minVal, maxVal } = useMemo(() => {
    if (regions.length === 0) return { minVal: 0, maxVal: 0 };
    const values = regions.map((r) => metricValue(r, metric));
    return {
      minVal: Math.min(...values),
      maxVal: Math.max(...values),
    };
  }, [regions, metric]);

  // Strict gate: never render an empty map shell or single-region placeholder.
  if (!summary || summary.distinct_regions < 2 || regions.length < 2) {
    return null;
  }

  const activeRegion =
    regions.find((r) => r.region_code === activeCode) ?? regions[0];
  const activeMetricDef = METRICS.find((m) => m.key === metric) ?? METRICS[0];

  function handleCellKeyDown(ev: React.KeyboardEvent<HTMLButtonElement>, index: number) {
    let nextIndex: number | null = null;
    if (ev.key === "ArrowRight" || ev.key === "ArrowDown") {
      nextIndex = (index + 1) % regions.length;
    } else if (ev.key === "ArrowLeft" || ev.key === "ArrowUp") {
      nextIndex = (index - 1 + regions.length) % regions.length;
    } else if (ev.key === "Home") {
      nextIndex = 0;
    } else if (ev.key === "End") {
      nextIndex = regions.length - 1;
    } else if (ev.key === "Escape") {
      setActiveCode(null);
      return;
    }
    if (nextIndex !== null) {
      ev.preventDefault();
      const target = regions[nextIndex];
      setActiveCode(target.region_code);
      cellRefs.current[nextIndex]?.focus();
    }
  }

  return (
    <section
      className="regional-choropleth no-print"
      aria-labelledby={headingId}
      data-testid="regional-choropleth"
    >
      <div className="choropleth-head">
        <div>
          <h2 id={headingId} className="choropleth-title">
            {heading}
          </h2>
          <p className="choropleth-sub">
            {summary.distinct_regions} regions with recorded employee region codes · counts reflect visible database rows only.
          </p>
        </div>

        <div className="choropleth-metrics" role="group" aria-label="Regional choropleth metric">
          {METRICS.map((m) => (
            <button
              key={m.key}
              type="button"
              className={`choropleth-metric-btn${metric === m.key ? " active" : ""}`}
              aria-pressed={metric === m.key}
              onClick={() => setMetric(m.key)}
            >
              {m.label}
            </button>
          ))}
        </div>
      </div>

      <div
        className="choropleth-grid"
        role="group"
        aria-label={`Regional ${activeMetricDef.label.toLowerCase()} density cells`}
      >
        {regions.map((bucket, idx) => {
          const val = metricValue(bucket, metric);
          const step = VIRIDIS_STEPS[stepIndexFor(val, minVal, maxVal)];
          const isSelected = activeRegion.region_code === bucket.region_code;
          const regionName = formatRegionLabel(bucket.region_code);

          return (
            <button
              key={bucket.region_code}
              ref={(el) => {
                cellRefs.current[idx] = el;
              }}
              type="button"
              className={`choropleth-cell${isSelected ? " is-active" : ""}`}
              style={{
                backgroundColor: step.bg,
                color: step.fg,
                borderColor: step.border,
              }}
              aria-pressed={isSelected}
              aria-describedby={tooltipId}
              aria-label={`${regionName} (${bucket.region_code}): ${bucket.updates_today} of ${bucket.eligible_count} eligible updates today, ${bucket.active_blockers} active blockers, ${bucket.employee_count} engineers`}
              onMouseEnter={() => setActiveCode(bucket.region_code)}
              onFocus={() => setActiveCode(bucket.region_code)}
              onClick={() => setActiveCode(bucket.region_code)}
              onKeyDown={(ev) => handleCellKeyDown(ev, idx)}
            >
              <span className="choropleth-cell-code mono">{bucket.region_code}</span>
              <span className="choropleth-cell-val mono">{val}</span>
              <span className="choropleth-cell-name" style={{ color: step.subFg }}>
                {regionName}
              </span>
            </button>
          );
        })}
      </div>

      <div className="choropleth-footer">
        <div
          id={tooltipId}
          className="choropleth-tooltip"
          role="region"
          aria-live="polite"
          aria-label="Selected region counts"
        >
          <div className="choropleth-tooltip-head">
            <span className="choropleth-tooltip-code mono">{activeRegion.region_code}</span>
            <span className="choropleth-tooltip-name">{formatRegionLabel(activeRegion.region_code)}</span>
          </div>
          <dl className="choropleth-tooltip-stats">
            <div>
              <dt>Updates today</dt>
              <dd className="mono">
                {activeRegion.updates_today} / {activeRegion.eligible_count} eligible
              </dd>
            </div>
            <div>
              <dt>Active blockers</dt>
              <dd className="mono">
                {activeRegion.active_blockers} ({activeRegion.blockers_today} today)
              </dd>
            </div>
            <div>
              <dt>Engineers</dt>
              <dd className="mono">{activeRegion.employee_count}</dd>
            </div>
          </dl>
        </div>

        <div
          className="choropleth-legend"
          aria-label={`Five-step viridis density legend from ${minVal} to ${maxVal} ${activeMetricDef.unit}`}
        >
          <span className="choropleth-legend-label mono">{minVal}</span>
          <div className="choropleth-legend-swatches" aria-hidden="true">
            {VIRIDIS_STEPS.map((s) => (
              <span
                key={s.bg}
                className="choropleth-legend-swatch"
                style={{ backgroundColor: s.bg }}
                title={s.label}
              />
            ))}
          </div>
          <span className="choropleth-legend-label mono">
            {maxVal} {activeMetricDef.unit}
          </span>
        </div>
      </div>

      {summary.unassigned_employees > 0 ? (
        <p className="choropleth-footnote">
          {summary.unassigned_employees} visible engineer{summary.unassigned_employees === 1 ? "" : "s"} without a{" "}
          <code className="mono">region_code</code> {summary.unassigned_employees === 1 ? "is" : "are"} excluded from regional totals.
        </p>
      ) : null}
    </section>
  );
}
