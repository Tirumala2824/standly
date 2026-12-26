"use client";

import { useSyncExternalStore, type CSSProperties } from "react";
import type { VoiceProviderMode } from "@standly/voice";
import type { AgentState } from "@/lib/types";

const BAR_COUNT = 56;
const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

function subscribeReducedMotion(onStoreChange: () => void): () => void {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return () => {};
  }
  const mql = window.matchMedia(REDUCED_MOTION_QUERY);
  if (typeof mql.addEventListener === "function") {
    mql.addEventListener("change", onStoreChange);
    return () => mql.removeEventListener("change", onStoreChange);
  }
  return () => {};
}

function getReducedMotionSnapshot(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia(REDUCED_MOTION_QUERY).matches;
}

function getReducedMotionServerSnapshot(): boolean {
  return false;
}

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
  isError = false,
  line,
  providerMode = "auto",
  autoSpeak = true,
  onProviderModeChange,
  onAutoSpeakChange,
  onRetry,
  onFallbackToText,
  shortcutsEnabled = true,
  onReadToggle,
}: {
  state: AgentState;
  getLevel: () => number;
  subscribeLevel: (listener: () => void) => () => void;
  speakerTag: string;
  caption: string;
  notice: string | null;
  isError?: boolean;
  line?: string;
  providerMode?: VoiceProviderMode;
  autoSpeak?: boolean;
  onProviderModeChange?: (mode: VoiceProviderMode) => void;
  onAutoSpeakChange?: (enabled: boolean) => void;
  onRetry?: () => void;
  onFallbackToText?: () => void;
  shortcutsEnabled?: boolean;
  onReadToggle: () => void;
}) {
  const level = useSyncExternalStore(subscribeLevel, getLevel, getLevel);
  const reducedMotion = useSyncExternalStore(
    subscribeReducedMotion,
    getReducedMotionSnapshot,
    getReducedMotionServerSnapshot,
  );
  const statusLabel: Record<AgentState, string> = {
    idle: "Standby",
    connecting: "Connecting mic…",
    listening: "Listening",
    thinking: "Checking updates",
    speaking: "Speaking",
    cancelled: "Cancelled",
    error: "Voice unavailable",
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

      <div
        className="eq-stage"
        data-state={state}
        data-reduced-motion={reducedMotion ? "true" : undefined}
        role="img"
        aria-label={`Voice line: ${statusLabel[state]}`}
      >
        {RESTING.map((rest, i) => {
          const centre = 1 - Math.abs(i - (BAR_COUNT - 1) / 2) / (BAR_COUNT / 2);
          const h =
            state === "listening" && !reducedMotion
              ? Math.max(0.04, Math.min(0.96, rest * 0.6 + level * (0.35 + 0.6 * centre)))
              : rest;
          const style = {
            "--h": h.toFixed(3),
            "--peak": (reducedMotion ? rest : PEAKS[i]).toFixed(3),
            "--d": reducedMotion ? "0ms" : `${(i * 53) % 640}ms`,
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
          <div className="deck-notice" role={isError ? "alert" : "status"}>
            <span>{notice}</span>
            {isError && onRetry ? (
              <>
                {" "}
                <button
                  type="button"
                  className="clear-btn"
                  onClick={onRetry}
                  style={{ marginLeft: 6 }}
                >
                  Retry
                </button>
              </>
            ) : null}
            {isError && onFallbackToText ? (
              <>
                {" "}
                <button
                  type="button"
                  className="clear-btn"
                  onClick={onFallbackToText}
                  style={{ marginLeft: 6 }}
                >
                  Focus text input
                </button>
              </>
            ) : null}
          </div>
        ) : null}
      </div>

      {onProviderModeChange && onAutoSpeakChange ? (
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: 8,
            alignItems: "center",
            justifyContent: "space-between",
            paddingTop: 8,
            borderTop: "1px solid var(--deck-line, rgba(255,255,255,0.12))",
            fontSize: 12,
          }}
        >
          <label style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <span>Voice engine</span>
            <select
              aria-label="Voice provider mode"
              value={providerMode}
              onChange={(ev) => onProviderModeChange(ev.target.value as VoiceProviderMode)}
              style={{
                fontSize: 12,
                minHeight: 28,
                padding: "2px 8px",
                borderRadius: "var(--r-control)",
                border: "1px solid var(--deck-line-strong)",
                background: "var(--deck-raised)",
                color: "var(--deck-text)",
              }}
            >
              <option value="auto">Auto (Server + Browser fallback)</option>
              <option value="browser">Browser local</option>
              <option value="server">Server API (PII-redacted)</option>
            </select>
          </label>
          <label style={{ display: "inline-flex", alignItems: "center", gap: 6, cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={autoSpeak}
              onChange={(ev) => onAutoSpeakChange(ev.target.checked)}
              style={{ width: 24, height: 24, accentColor: "var(--lime)", cursor: "pointer" }}
            />
            <span>Spoken replies</span>
          </label>
          <span style={{ opacity: 0.72 }}>PII redacted · mic active only while listening</span>
        </div>
      ) : null}
    </aside>
  );
}
