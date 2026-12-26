import Link from "next/link";
import { TIME_RANGES, TIME_RANGE_LABELS, buildRangeQuery } from "@/lib/server";
import type { HeatmapRange } from "@/lib/types";

export type TimeRangeToggleProps = {
  basePath: string;
  activeRange: HeatmapRange;
  preserveParams?: {
    date?: string;
    team?: string;
    source?: string;
    status?: string;
  };
  label?: string;
  className?: string;
  inline?: boolean;
};

export default function TimeRangeToggle({
  basePath,
  activeRange,
  preserveParams,
  label = "Time range",
  className,
  inline = false,
}: TimeRangeToggleProps) {
  return (
    <nav
      className={className ? `tabs-row ${className}` : "tabs-row"}
      style={inline ? { marginBottom: 0 } : undefined}
      aria-label={label}
    >
      {TIME_RANGES.map((range) => {
        const active = range === activeRange;
        return (
          <Link
            key={range}
            href={buildRangeQuery(basePath, range, preserveParams)}
            className={`filter-pill${active ? " active" : ""}`}
            aria-current={active ? "page" : undefined}
          >
            {TIME_RANGE_LABELS[range]}
          </Link>
        );
      })}
    </nav>
  );
}
