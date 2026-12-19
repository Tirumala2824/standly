"use client";

import Link from "next/link";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import SignalStrip from "./SignalStrip";
import {
  answerQuestion,
  formatShortDate,
  KIND_LABEL,
  summarizeForSpeech,
} from "@/lib/brief";
import type {
  AgentReply,
  AgentState,
  Commitment,
  DailyReport,
  Insight,
  UpdateRow,
} from "@/lib/types";
import { useVoice } from "@/lib/voice";

const STATE_TEXT: Record<AgentState, string> = {
  idle: "Standby · press Space to talk",
  listening: "TX · Mic live — listening",
  thinking: "RX · Checking source updates…",
  speaking: "On air · speaking brief",
};

type Props = {
  date: string;
  openingLine: string;
  briefItems: Insight[];
  remainingItems: Insight[];
  report: DailyReport;
  allUpdates: UpdateRow[];
  dayUpdates: UpdateRow[];
  commitments: Commitment[];
  previewState?: AgentState;
};

export default function AgentStage({
  date,
  openingLine,
  briefItems,
  remainingItems,
  report,
  allUpdates,
  dayUpdates,
  commitments,
  previewState,
}: Props) {
  const inputRef = useRef<HTMLInputElement>(null);
  const [question, setQuestion] = useState("");
  const [activeItemId, setActiveItemId] = useState<string | null>(
    previewState === "speaking" ? briefItems[0]?.id ?? null : null
  );
  const [agentCaption, setAgentCaption] = useState<string>(() => {
    if (previewState === "speaking") {
      return briefItems[0] ? summarizeForSpeech(briefItems[0]) : openingLine;
    }
    if (previewState === "thinking") {
      return `Searching ${allUpdates.length} updates for blockers and quoted evidence…`;
    }
    return "";
  });
  const [lastHeard, setLastHeard] = useState<string>(
    previewState === "listening" ? "Show me what’s blocking the auth work…" : ""
  );
  const [reply, setReply] = useState<AgentReply | null>(null);

  const runQueryRef = useRef<(q: string, shouldSpeak: boolean) => void>(() => {});

  const voice = useVoice({
    initialState: previewState ?? "idle",
    onFinalTranscript: (transcript) => {
      setLastHeard(transcript);
      runQueryRef.current(transcript, true);
    },
  });

  const runQuery = useCallback(
    (raw: string, shouldSpeak: boolean) => {
      const cleaned = raw.trim();
      if (!cleaned) return;
      voice.interrupt();
      voice.clearNotice();
      setLastHeard(cleaned);
      setQuestion("");
      voice.setState("thinking");
      setAgentCaption(`Checking ${allUpdates.length} source updates for “${cleaned}”…`);

      window.setTimeout(() => {
        const result = answerQuestion(cleaned, report, allUpdates, dayUpdates, commitments);
        setReply(result);
        setActiveItemId(result.matchedInsightId ?? null);
        setAgentCaption(result.spoken);
        if (shouldSpeak) {
          voice.speak(result.spoken, () => setActiveItemId(null));
        } else {
          voice.setState("idle");
        }
      }, 420);
    },
    [allUpdates, commitments, dayUpdates, report, voice]
  );

  runQueryRef.current = runQuery;

  const readBriefAloud = useCallback(() => {
    if (voice.state === "speaking") {
      voice.interrupt();
      setActiveItemId(null);
      return;
    }
    const lead =
      briefItems.length <= 2
        ? `${openingLine} ${briefItems.map(summarizeForSpeech).join(" ")}`
        : `${openingLine} I listed the top ${briefItems.length} items on screen. Press any item to hear it or inspect its quotes.`;
    setActiveItemId(briefItems[0]?.id ?? null);
    setAgentCaption(lead);
    voice.speak(lead, () => setActiveItemId(null));
  }, [briefItems, openingLine, voice]);

  const readSingleItem = useCallback(
    (item: Insight) => {
      const text = summarizeForSpeech(item);
      setActiveItemId(item.id);
      setAgentCaption(text);
      voice.speak(text, () => setActiveItemId(null));
    },
    [voice]
  );

  // Keyboard-first shortcuts: Space = talk/interrupt, / = focus text input, R = read brief, Esc = stop
  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      const tag = (ev.target as HTMLElement | null)?.tagName;
      const inField = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";

      if (ev.key === "Escape") {
        voice.interrupt();
        setActiveItemId(null);
        return;
      }

      if (inField) return;

      if (ev.code === "Space") {
        ev.preventDefault();
        voice.toggleListening();
      } else if (ev.key === "/") {
        ev.preventDefault();
        inputRef.current?.focus();
      } else if (ev.key.toLowerCase() === "r" && !ev.metaKey && !ev.ctrlKey && !ev.altKey) {
        ev.preventDefault();
        readBriefAloud();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [readBriefAloud, voice]);

  const activeCaptionSpeaker = useMemo(() => {
    if (voice.state === "listening") return "YOU · LIVE";
    if (voice.state === "thinking") return "STANDLY · INDEXING";
    if (voice.state === "speaking") return "STANDLY · SPEAKING";
    return reply ? "STANDLY · SUMMARY" : lastHeard ? "LAST QUESTION" : "STANDLY";
  }, [lastHeard, reply, voice.state]);

  const activeCaptionBody = useMemo(() => {
    if (voice.state === "listening") {
      return voice.interimTranscript || lastHeard || "Speak now — release or press Space when done.";
    }
    if (voice.state === "thinking") {
      return agentCaption || "Matching updates and extracting source quotes…";
    }
    if (voice.state === "speaking") {
      return agentCaption || openingLine;
    }
    return agentCaption || "Ask a question by voice or text, e.g. “what’s blocking the auth work?”";
  }, [agentCaption, lastHeard, openingLine, voice.interimTranscript, voice.state]);

  const pttLabel =
    voice.state === "listening"
      ? "Stop listening (Space)"
      : voice.state === "speaking"
      ? "Interrupt & talk (Space)"
      : "Push to talk (Space)";

  return (
    <section className="intercom" aria-label="Standly voice agent briefing">
      <SignalStrip state={voice.state} level={voice.level} />

      <div className="brief-col">
        <div className="status-bar">
          <div className="state-label" data-state={voice.state} aria-live="polite">
            <span className="state-dot" aria-hidden="true" />
            <span>{STATE_TEXT[voice.state]}</span>
          </div>
          <button
            type="button"
            className="read-btn"
            onClick={readBriefAloud}
            aria-label={voice.state === "speaking" ? "Stop reading brief" : "Read today's brief aloud"}
          >
            {voice.state === "speaking" ? "Stop audio (Esc)" : "Read brief (R)"}
          </button>
        </div>

        <h1 className="agent-lead">{openingLine}</h1>

        {/* Live caption line — always understandable without sound */}
        <div className="caption-strip" data-state={voice.state} aria-live="polite">
          <div className="caption-row">
            <span className="caption-speaker">{activeCaptionSpeaker}</span>
            <p className="caption-text">{activeCaptionBody}</p>
          </div>
          {voice.notice && (
            <p className="notice-line" role="status">
              {voice.notice}
            </p>
          )}
        </div>

        {/* Voice + always-available text input */}
        <form
          className="voice-dock"
          onSubmit={(ev) => {
            ev.preventDefault();
            runQuery(question, true);
          }}
        >
          <button
            type="button"
            className="ptt-btn"
            data-active={voice.state === "listening" || voice.state === "speaking"}
            onClick={() => {
              void voice.toggleListening();
            }}
            aria-pressed={voice.state === "listening"}
            aria-label={pttLabel}
          >
            <span aria-hidden="true">{voice.state === "listening" ? "●" : "◉"}</span>
            {pttLabel}
          </button>
          <input
            ref={inputRef}
            className="prompt-input"
            type="text"
            value={question}
            onChange={(ev) => setQuestion(ev.target.value)}
            placeholder="Ask by text: “what’s blocking the auth work?”"
            aria-label="Ask Standly a question"
          />
          <button type="submit" className="ask-btn">
            Ask
          </button>
        </form>
        <div className="dock-hints">
          <span>Space: talk / interrupt</span>
          <span>/: type question</span>
          <span>R: read brief</span>
          <span>Esc: stop</span>
          {!voice.recognitionSupported && (
            <span>Voice recognition unavailable in this browser — text input active</span>
          )}
        </div>

        {/* Spoken & typed answer with sources ALWAYS visible on screen */}
        {reply && (
          <section className="reply-panel" aria-label="Answer with cited sources">
            <div className="reply-header">
              <span className="eyebrow">Answer · sources cited</span>
              <span className="reply-q">“{reply.question}”</span>
            </div>
            <p className="reply-lead">{reply.lead}</p>
            {reply.items.length > 0 && (
              <ul className="reply-list">
                {reply.items.map((line, idx) => (
                  <li key={idx}>{line}</li>
                ))}
              </ul>
            )}
            {reply.sources.length > 0 && (
              <div className="sources-row">
                <span className="eyebrow">Evidence updates</span>
                <ul className="source-chip-list">
                  {reply.sources.map((s, idx) => (
                    <li key={`${s.update_id}-${idx}`} className="source-line">
                      <span className="source-meta">
                        #{s.update_id} · {s.employee} · {formatShortDate(s.date)}
                      </span>
                      “{s.quote}”
                      {s.call_id ? (
                        <>
                          {" · "}
                          <Link href={`/calls/${s.call_id}`} className="mono" style={{ fontSize: 11, whiteSpace: "nowrap" }}>
                            Call #{s.call_id} →
                          </Link>
                        </>
                      ) : null}
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </section>
        )}

        {/* Today's Brief — 2 to 4 cue cards */}
        <section className="brief-section" aria-label="Today's brief">
          <div className="brief-head">
            <span className="eyebrow">Today&apos;s brief · {briefItems.length} item{briefItems.length === 1 ? "" : "s"}</span>
            <span className="eyebrow">{formatShortDate(date)}</span>
          </div>

          {briefItems.length === 0 ? (
            <div className="cue-card">
              <div>
                <h2 className="cue-title">No attention items flagged on {formatShortDate(date)}</h2>
                <p className="cue-body">Every engineer update logged for this day is clear of open blockers or dependencies.</p>
              </div>
            </div>
          ) : (
            <div className="cue-list">
              {briefItems.map((item, idx) => {
                const isReading = activeItemId === item.id && voice.state === "speaking";
                const isDimmed = Boolean(activeItemId) && activeItemId !== item.id && voice.state === "speaking";
                const num = String(idx + 1).padStart(2, "0");
                const itemHref = `/items/${item.id}?date=${encodeURIComponent(date)}`;
                return (
                  <article
                    key={item.id}
                    className={`cue-card${item.severity === "high" ? " high" : ""}${isReading ? " is-reading" : ""}${isDimmed ? " is-dimmed" : ""}`}
                  >
                    <div>
                      <div className="cue-kicker">
                        <span>Cue {num} · {KIND_LABEL[item.kind]}</span>
                        <span className={item.severity === "high" ? "sev-high" : ""}>
                          {item.severity}
                        </span>
                      </div>
                      <h2 className="cue-title">
                        <Link href={itemHref}>{item.title}</Link>
                      </h2>
                      <p className="cue-body">{item.body}</p>
                      <Link href={itemHref} className="cue-evidence-link">
                        {item.evidence.length} source update{item.evidence.length === 1 ? "" : "s"} · open item →
                      </Link>
                    </div>
                    <div className="cue-actions">
                      <button
                        type="button"
                        className="cue-play"
                        onClick={() => readSingleItem(item)}
                        aria-label={`Read aloud: ${item.title}`}
                      >
                        Read aloud
                      </button>
                    </div>
                  </article>
                );
              })}
            </div>
          )}

          {remainingItems.length > 0 && (
            <details className="more-fold">
              <summary>
                + {remainingItems.length} additional open item{remainingItems.length === 1 ? "" : "s"} on {formatShortDate(date)} (click to expand)
              </summary>
              <ul className="more-list">
                {remainingItems.map((item) => (
                  <li key={item.id}>
                    <Link href={`/items/${item.id}?date=${encodeURIComponent(date)}`}>
                      {item.title}
                    </Link>
                    <span className="eyebrow">
                      {KIND_LABEL[item.kind]} · {item.severity} · {item.evidence.length} quote{item.evidence.length === 1 ? "" : "s"}
                    </span>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </section>
      </div>
    </section>
  );
}
