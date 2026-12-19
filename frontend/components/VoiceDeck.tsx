"use client";

import type { AgentState } from "@/lib/types";

const BAR_COUNT = 16;

export default function VoiceDeck({
  state,
  level,
  speakerTag,
  caption,
  notice,
  onReadToggle,
}: {
  state: AgentState;
  level: number;
  speakerTag: string;
  caption: string;
  notice: string | null;
  onReadToggle: () => void;
}) {
  const statusLabel: Record<AgentState, string> = {
    idle: "Standby",
    listening: `Mic live · ${Math.round(level * 100)}%`,
    thinking: "Scanning updates",
    speaking: "On air",
  };

  return (
    <aside className="deck-card" data-state={state} aria-label="Voice channel state">
      <div className="deck-top">
        <span className="deck-status" aria-live="polite">
          {statusLabel[state]}
        </span>
        <button
          type="button"
          className="deck-read-btn"
          onClick={onReadToggle}
          aria-label={state === "speaking" ? "Stop audio" : "Read brief aloud"}
        >
          {state === "speaking" ? "Stop (Esc)" : "Read (R)"}
        </button>
      </div>

      <div
        className="eq-stage"
        data-state={state}
        role="img"
        aria-label={`Voice visualizer: ${state}`}
      >
        {Array.from({ length: BAR_COUNT }).map((_, i) => {
          const distFromCenter = Math.abs(i - (BAR_COUNT - 1) / 2) / (BAR_COUNT / 2);
          const envelope = 1 - distFromCenter * 0.55;
          const dynamicHeight =
            state === "listening"
              ? `${Math.round(Math.max(16, Math.min(96, 18 + level * 82 * envelope + ((i % 3) * 6))))}%`
              : undefined;
          return (
            <span
              key={i}
              className="eq-bar"
              style={dynamicHeight ? { height: dynamicHeight } : undefined}
            />
          );
        })}
      </div>

      <div>
        <p className="deck-caption" aria-live="polite">
          <span className="deck-caption-tag">{speakerTag}</span>
          {caption}
        </p>
        {notice ? (
          <p className="deck-notice" role="status">
            {notice}
          </p>
        ) : null}
      </div>
    </aside>
  );
}
