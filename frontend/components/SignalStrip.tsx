"use client";

import type { AgentState } from "@/lib/types";

const BAR_COUNT = 20;

export default function SignalStrip({
  state,
  level,
}: {
  state: AgentState;
  level: number;
}) {
  // Bottom-up lit count during live listening (minimum 3 bars visible so mic-live reads without sound).
  const litBars =
    state === "listening" ? Math.max(3, Math.min(BAR_COUNT, Math.round(level * BAR_COUNT) + 3)) : 0;

  return (
    <div
      className="signal-strip"
      data-state={state}
      role="img"
      aria-label={`Agent audio state: ${state}${state === "listening" ? `, input level ${Math.round(level * 100)}%` : ""}`}
    >
      {Array.from({ length: BAR_COUNT }).map((_, i) => {
        const fromBottom = BAR_COUNT - 1 - i;
        const isLit = state === "listening" && fromBottom < litBars;
        const isCadence = state === "speaking" && i >= 2 && i <= 15;
        const cls = ["signal-bar", isLit ? "lit" : "", isCadence ? "cadence" : ""]
          .filter(Boolean)
          .join(" ");
        return <span key={i} className={cls} />;
      })}
    </div>
  );
}
