"use client";

import { useSyncExternalStore, type CSSProperties } from "react";
import type { AgentState } from "@/lib/types";

const BAR_COUNT = 56;

// A still voice print: a soft envelope with some speech-like variation, fixed per bar.
const RESTING = Array.from({ length: BAR_COUNT }, (_, i) => {
  const t = i / (BAR_COUNT - 1);
  const envelope = Math.sin(Math.PI * t) ** 0.8;
  const grain = 0.45 + 0.55 * Math.abs(Math.sin(i * 0.93) * Math.sin(i * 0.37 + 1.2));
  return Math.max(0.04, 0.42 * envelope * grain);
});
const PEAKS = RESTING.map((h, i) => Math.min(0.96, h * 2.1 + 0.18 + ((i * 7) % 5) * 0.03));

export default function VoiceDeck({
  state,
  getLevel,
  subscribeLevel,
  speakerTag,
  caption,
  notice,
  line,
  shortcutsEnabled = true,
  onReadToggle,
}: {
  state: AgentState;
  getLevel: () => number;
  subscribeLevel: (listener: () => void) => () => void;
  speakerTag: string;
  caption: string;
  notice: string | null;
  line?: string;
  shortcutsEnabled?: boolean;
  onReadToggle: () => void;
}) {
  const level = useSyncExternalStore(subscribeLevel, getLevel, getLevel);
  const statusLabel: Record<AgentState, string> = {
    idle: "Standby",
    listening: "Listening",
    thinking: "Checking updates",
    speaking: "Speaking",
    cancelled: "Cancelled",
    error: "Error",
  };

  return (
    <aside className="deck-card" data-state={state} aria-label="Voice line">
      <div className="deck-top">
        <div className="deck-status-row">
          <span className="deck-status" role="status" aria-live="polite" aria-atomic="true">
            <span className="deck-status-dot" aria-hidden="true" />
            {statusLabel[state]}
          </span>
          {state === "listening" ? (
            <span className="deck-level" aria-hidden="true">
              · {Math.round(level * 100)}%
            </span>
          ) : null}
          {line ? <span className="deck-line">{line}</span> : null}
        </div>
        <button
          type="button"
          className="deck-read-btn"
          onClick={onReadToggle}
        >
          {state === "speaking" ? "Stop" : "Read aloud"}
          <span className="sr-only">{state === "speaking" ? " audio" : " brief"}</span>
          {state === "speaking" ? (
            <kbd aria-hidden="true">Esc</kbd>
          ) : shortcutsEnabled ? (
            <kbd aria-hidden="true">R</kbd>
          ) : null}
        </button>
      </div>

      <div className="eq-stage" data-state={state} role="img" aria-label={`Voice line: ${statusLabel[state]}`}>
        {RESTING.map((rest, i) => {
          const centre = 1 - Math.abs(i - (BAR_COUNT - 1) / 2) / (BAR_COUNT / 2);
          const h =
            state === "listening"
              ? Math.max(0.04, Math.min(0.96, rest * 0.6 + level * (0.35 + 0.6 * centre)))
              : rest;
          const style = {
            "--h": h.toFixed(3),
            "--peak": PEAKS[i].toFixed(3),
            "--d": `${(i * 53) % 640}ms`,
          } as CSSProperties;
          return <span key={i} className="eq-bar" style={style} />;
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
