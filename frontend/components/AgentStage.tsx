"use client";

import Link from "next/link";
import ActionLink from "@/components/ActionLink";
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import FilterPillGroup from "./FilterPillGroup";
import VoiceDeck from "./VoiceDeck";
import { Tag, severityTone } from "./Tags";
import {
  buildEmployeeMeta,
  buildSuggestedPrompts,
  capitalize,
  cleanTitle,
  extractTopBlockerTerms,
  formatLabel,
  formatShortDate,
  humanizeDates,
  summarizeForSpeech,
  uniqueInsights,
} from "@/lib/brief";
import { errorText, postJSON } from "@/lib/api";
import type {
  AgentReply,
  AgentState,
  Commitment,
  DailyReport,
  Employee,
  Insight,
  UpdateRow,
} from "@/lib/types";
import { useVoice } from "@/lib/voice";
import { useDisclosureFocus } from "@/lib/useDisclosureFocus";

const SHORTCUTS_STORAGE_KEY = "standly.ask.shortcutsEnabled";
let inMemoryShortcutsEnabled = true;
const shortcutListeners = new Set<() => void>();

function readShortcutsEnabled(): boolean {
  if (typeof window === "undefined") return true;
  try {
    const stored = window.localStorage.getItem(SHORTCUTS_STORAGE_KEY);
    if (stored === "false") return false;
    if (stored === "true") return true;
  } catch {
    return inMemoryShortcutsEnabled;
  }
  return inMemoryShortcutsEnabled;
}

function writeShortcutsEnabled(next: boolean): void {
  inMemoryShortcutsEnabled = next;
  if (typeof window !== "undefined") {
    try {
      window.localStorage.setItem(SHORTCUTS_STORAGE_KEY, String(next));
    } catch {
      // Fall back to in-memory state when storage is unavailable (e.g. private browsing).
    }
  }
  shortcutListeners.forEach((listener) => listener());
}

function subscribeShortcuts(listener: () => void): () => void {
  shortcutListeners.add(listener);
  const onStorage = (ev: StorageEvent) => {
    if (ev.key === SHORTCUTS_STORAGE_KEY) listener();
  };
  if (typeof window !== "undefined") {
    window.addEventListener("storage", onStorage);
  }
  return () => {
    shortcutListeners.delete(listener);
    if (typeof window !== "undefined") {
      window.removeEventListener("storage", onStorage);
    }
  };
}

const INTERACTIVE_TARGET_SELECTOR = [
  "input",
  "textarea",
  "select",
  "button",
  "a[href]",
  "summary",
  "[contenteditable='']",
  "[contenteditable='true']",
  "[role='button']",
  "[role='link']",
  "[role='textbox']",
  "[role='searchbox']",
  "[role='combobox']",
  "[role='listbox']",
  "[role='menuitem']",
  "[role='menuitemcheckbox']",
  "[role='menuitemradio']",
  "[role='option']",
  "[role='radio']",
  "[role='checkbox']",
  "[role='switch']",
  "[role='tab']",
  "[role='slider']",
  "[role='spinbutton']",
].join(", ");

function isEditableOrInteractiveTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  if (target instanceof HTMLElement && target.isContentEditable) return true;
  return target.closest(INTERACTIVE_TARGET_SELECTOR) !== null;
}

type Props = {
  date: string;
  openingPrefix: string;
  openingHighlight: string;
  openingSuffix: string;
  openingFacts: string;
  openingFull: string;
  voiceLine?: string;
  report: DailyReport;
  employees: Employee[];
  totalUpdatesCount: number;
  dayUpdates: UpdateRow[];
  commitments: Commitment[];
  previewState?: AgentState;
};

export default function AgentStage({
  date,
  openingPrefix,
  openingHighlight,
  openingSuffix,
  openingFacts,
  openingFull,
  voiceLine,
  report,
  employees,
  totalUpdatesCount,
  dayUpdates,
  commitments,
  previewState,
}: Props) {
  const inputRef = useRef<HTMLInputElement>(null);
  const answerCardRef = useRef<HTMLElement>(null);
  const shortcutsEnabled = useSyncExternalStore(
    subscribeShortcuts,
    readShortcutsEnabled,
    () => true
  );

  const dedupedInsights = useMemo(() => uniqueInsights(report.insights), [report.insights]);
  const empMeta = useMemo(() => buildEmployeeMeta(employees), [employees]);
  const suggestedPrompts = useMemo(
    () => buildSuggestedPrompts(report, dayUpdates, commitments),
    [commitments, dayUpdates, report]
  );
  const dynamicPlaceholder = useMemo(() => {
    const terms = extractTopBlockerTerms(dayUpdates, 1);
    const firstOpenEmp = dedupedInsights[0]?.employees[0]?.split(/\s+/)[0];
    if (terms[0] && firstOpenEmp) return `Ask about ${terms[0]} or ${firstOpenEmp}`;
    if (firstOpenEmp) return `Ask about ${firstOpenEmp}`;
    return "Ask about today's updates";
  }, [dayUpdates, dedupedInsights]);

  // Interactive filter state driven entirely by live records
  const [selectedTeam, setSelectedTeam] = useState<string>("all");
  const [selectedKind, setSelectedKind] = useState<string>("all");
  const [selectedPerson, setSelectedPerson] = useState<string | null>(null);
  const [searchText, setSearchText] = useState("");
  const [showAll, setShowAll] = useState(false);

  const [question, setQuestion] = useState("");
  const [activeItemId, setActiveItemId] = useState<string | null>(
    previewState === "speaking" ? dedupedInsights[0]?.id ?? null : null
  );
  const [agentCaption, setAgentCaption] = useState<string>(() => {
    if (previewState === "speaking" && dedupedInsights[0]) {
      return summarizeForSpeech(dedupedInsights[0]);
    }
    if (previewState === "thinking") {
      return `Checking ${totalUpdatesCount} updates for ${formatShortDate(date)}`;
    }
    if (previewState === "listening") {
      return suggestedPrompts[0] ?? `${dayUpdates.length} updates ready`;
    }
    return suggestedPrompts[0] ? `Try “${capitalize(suggestedPrompts[0])}”` : `${dayUpdates.length} updates ready`;
  });
  const [lastHeard, setLastHeard] = useState<string>("");
  const [reply, setReply] = useState<AgentReply | null>(null);
  const [liveAnnouncement, setLiveAnnouncement] = useState<string>("");

  useDisclosureFocus({
    open: reply !== null,
    containerRef: answerCardRef,
    returnFocus: inputRef,
    focusOnOpen: false,
    onClose: () => {
      setReply(null);
      setActiveItemId(null);
    },
  });
  const [speakTypedReplies, setSpeakTypedReplies] = useState(false);
  const filterMountedRef = useRef(false);
  const filterTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const abortRef = useRef<AbortController | null>(null);
  const querySeqRef = useRef(0);
  const runQueryRef = useRef<(q: string, shouldSpeak: boolean) => void>(() => {});

  const voice = useVoice({
    initialState: previewState ?? "idle",
    onFinalTranscript: (transcript) => {
      setLastHeard(transcript);
      runQueryRef.current(transcript, true);
    },
  });

  const {
    state: voiceState,
    setState: setVoiceState,
    providerMode,
    setProviderMode,
    autoSpeak,
    setAutoSpeak,
    recognitionSupported,
    notice: voiceNotice,
    error: voiceError,
    interimTranscript,
    getLevel,
    subscribeLevel,
    startListening,
    toggleListening,
    speak,
    interrupt,
    clearNotice,
  } = voice;

  const voiceStateRef = useRef<AgentState>(voiceState);
  useEffect(() => {
    voiceStateRef.current = voiceState;
  }, [voiceState]);

  const abortActiveQuery = useCallback(() => {
    querySeqRef.current += 1;
    abortRef.current?.abort();
    abortRef.current = null;
  }, []);

  const cancelActiveQuery = useCallback(
    (caption = "Query cancelled.") => {
      const current = voiceStateRef.current;
      const wasActive =
        abortRef.current !== null ||
        current === "thinking" ||
        current === "speaking" ||
        current === "listening";
      abortActiveQuery();
      interrupt();
      setActiveItemId(null);
      if (wasActive && current === "thinking") {
        setVoiceState("idle");
        setAgentCaption(caption);
      } else if (wasActive) {
        setVoiceState("idle");
      }
    },
    [abortActiveQuery, interrupt, setVoiceState]
  );

  useEffect(() => {
    return () => {
      abortActiveQuery();
    };
  }, [abortActiveQuery]);

  const runQuery = useCallback(
    (raw: string, shouldSpeak: boolean) => {
      const cleaned = raw.trim();
      if (!cleaned) return;
      abortActiveQuery();
      const seq = querySeqRef.current;
      const controller = new AbortController();
      abortRef.current = controller;

      interrupt();
      clearNotice();
      setLastHeard(cleaned);
      setQuestion("");
      setVoiceState("thinking");
      setAgentCaption(`Checking ${dayUpdates.length} updates for “${cleaned}”`);

      void (async () => {
        let startedSpeaking = false;
        let endedWithStatus = false;
        try {
          const res = await postJSON<AgentReply>(
            "/api/voice/query",
            {
              question: cleaned,
              date,
            },
            { signal: controller.signal }
          );
          if (controller.signal.aborted || querySeqRef.current !== seq) {
            return;
          }
          if (!res.ok) {
            endedWithStatus = true;
            setVoiceState("error");
            setAgentCaption(errorText(res.data, `Voice query failed (${res.status})`));
            return;
          }
          const result = res.data as AgentReply;
          setReply(result);
          setActiveItemId(result.matchedInsightId ?? null);
          setAgentCaption(result.spoken);
          if (filterTimerRef.current) {
            clearTimeout(filterTimerRef.current);
            filterTimerRef.current = null;
          }
          const sourceCount = result.sources.length;
          const sourceSummary = sourceCount === 1 ? "1 source" : `${sourceCount} sources`;
          setLiveAnnouncement(`${result.lead} (${sourceSummary})`);
          if (shouldSpeak && autoSpeak) {
            startedSpeaking = true;
            speak(result.spoken, () => setActiveItemId(null));
          }
        } catch (err) {
          const isAbort =
            controller.signal.aborted ||
            querySeqRef.current !== seq ||
            (err instanceof Error && err.name === "AbortError");
          if (isAbort) return;
          setVoiceState("error");
          setAgentCaption("Could not reach the voice service. Please try again.");
        } finally {
          if (abortRef.current === controller) {
            abortRef.current = null;
          }
          if (!startedSpeaking && !endedWithStatus && !controller.signal.aborted && querySeqRef.current === seq) {
            setVoiceState("idle");
          }
        }
      })();
    },
    [abortActiveQuery, autoSpeak, clearNotice, date, dayUpdates.length, interrupt, setVoiceState, speak]
  );

  useEffect(() => {
    runQueryRef.current = runQuery;
  }, [runQuery]);

  const readBriefAloud = useCallback(() => {
    abortActiveQuery();
    if (voiceStateRef.current === "speaking") {
      interrupt();
      setActiveItemId(null);
      return;
    }
    const lead =
      dedupedInsights.length <= 2
        ? `${openingFull} ${dedupedInsights.map(summarizeForSpeech).join(" ")}`
        : `${openingFull} Top ${Math.min(4, dedupedInsights.length)} items are highlighted on screen.`;
    setActiveItemId(dedupedInsights[0]?.id ?? null);
    setAgentCaption(lead);
    speak(lead, () => setActiveItemId(null));
  }, [abortActiveQuery, dedupedInsights, interrupt, openingFull, speak]);

  const readSingleItem = useCallback(
    (item: Insight) => {
      abortActiveQuery();
      const text = summarizeForSpeech(item);
      setActiveItemId(item.id);
      setAgentCaption(text);
      speak(text, () => setActiveItemId(null));
    },
    [abortActiveQuery, speak]
  );

  // Keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        if (ev.isComposing) return;
        cancelActiveQuery();
        return;
      }
      if (!shortcutsEnabled) return;
      if (ev.defaultPrevented || ev.isComposing || ev.ctrlKey || ev.metaKey || ev.altKey) return;
      if (isEditableOrInteractiveTarget(ev.target)) return;
      if (ev.key === "/") {
        ev.preventDefault();
        inputRef.current?.focus();
      } else if (ev.key.toLowerCase() === "r") {
        ev.preventDefault();
        readBriefAloud();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [cancelActiveQuery, readBriefAloud, shortcutsEnabled]);

  // Dynamically derive filter options strictly from today's live insights & employees
  const availableTeams = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of dedupedInsights) {
      for (const name of item.employees) {
        const team = empMeta[name]?.team;
        if (team) counts.set(team, (counts.get(team) ?? 0) + 1);
      }
    }
    return Array.from(counts.entries())
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
  }, [dedupedInsights, empMeta]);

  const availableKinds = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of dedupedInsights) {
      counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1);
    }
    return Array.from(counts.entries()).map(([kind, count]) => ({ kind, count }));
  }, [dedupedInsights]);

  // People pulse strip (shows employees reported today; dot strictly means open blocker vs clear — never a judgement)
  const openEmployeesSet = useMemo(() => {
    const s = new Set<string>();
    for (const item of dedupedInsights) {
      for (const name of item.employees) s.add(name);
    }
    return s;
  }, [dedupedInsights]);

  const rosterPeople = useMemo(() => {
    const names = Array.from(new Set(dayUpdates.map((u) => u.employee_name)));
    return names
      .sort((a, b) => {
        const ao = openEmployeesSet.has(a) ? 0 : 1;
        const bo = openEmployeesSet.has(b) ? 0 : 1;
        return ao - bo || a.localeCompare(b);
      })
      .map((name) => ({
        name,
        firstName: name.split(/\s+/)[0],
        hasOpen: openEmployeesSet.has(name),
        meta: empMeta[name],
      }));
  }, [dayUpdates, empMeta, openEmployeesSet]);

  const filteredInsights = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return dedupedInsights.filter((item) => {
      if (selectedPerson && !item.employees.includes(selectedPerson)) return false;
      if (selectedTeam !== "all") {
        const inTeam = item.employees.some((n) => empMeta[n]?.team === selectedTeam);
        if (!inTeam) return false;
      }
      if (selectedKind !== "all" && item.kind !== selectedKind) return false;
      if (q) {
        const hay = `${item.title} ${item.body} ${item.employees.join(" ")} ${item.evidence.map((e) => e.quote).join(" ")}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [dedupedInsights, empMeta, searchText, selectedKind, selectedPerson, selectedTeam]);

  const visibleInsights = showAll || selectedPerson || selectedTeam !== "all" || selectedKind !== "all" || searchText.trim()
    ? filteredInsights
    : filteredInsights.slice(0, 4);

  const hiddenCount = filteredInsights.length - visibleInsights.length;

  useEffect(() => {
    if (!filterMountedRef.current) {
      filterMountedRef.current = true;
      return;
    }
    if (filterTimerRef.current) {
      clearTimeout(filterTimerRef.current);
    }
    filterTimerRef.current = setTimeout(() => {
      const count = filteredInsights.length;
      const noun = count === 1 ? "item" : "items";
      if (selectedPerson) {
        setLiveAnnouncement(`${selectedPerson}: ${count} ${noun}`);
      } else if (selectedTeam !== "all" || selectedKind !== "all" || searchText.trim()) {
        setLiveAnnouncement(`${count} open ${noun} matching current filters`);
      } else {
        setLiveAnnouncement(`Showing all ${count} open ${noun}`);
      }
      filterTimerRef.current = null;
    }, 350);
    return () => {
      if (filterTimerRef.current) {
        clearTimeout(filterTimerRef.current);
        filterTimerRef.current = null;
      }
    };
  }, [filteredInsights.length, searchText, selectedKind, selectedPerson, selectedTeam]);

  const speakerTag =
    voiceState === "connecting"
      ? "Mic"
      : voiceState === "listening"
      ? "You"
      : voiceState === "thinking"
      ? "Checking"
      : voiceState === "speaking"
      ? "Standly"
      : voiceState === "cancelled"
      ? "Cancelled"
      : voiceState === "error"
      ? "Notice"
      : reply
      ? "Answer"
      : lastHeard
      ? "Heard"
      : "Ready";

  const deckCaption =
    voiceState === "listening"
      ? interimTranscript || agentCaption
      : agentCaption;

  const pttText =
    voiceState === "connecting"
      ? "Connecting…"
      : voiceState === "listening"
      ? "Stop listening"
      : voiceState === "thinking"
      ? "Cancel"
      : voiceState === "speaking"
      ? "Interrupt"
      : "Push to talk";

  return (
    <div>
      <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {liveAnnouncement}
      </div>
      {/* Hero: the day's headline | the voice line */}
      <section className="hero-grid" aria-label="Voice brief">
        <div className="verdict-card">
          <div className="verdict-text">
            <h1 className="verdict-headline">
              {openingPrefix}
              <span className="verdict-highlight">{openingHighlight}</span>
              {openingSuffix}
            </h1>
            <p className="verdict-facts">{openingFacts}</p>
          </div>

          {suggestedPrompts.length > 0 && (
            <div className="prompt-chips" aria-label="Live suggested questions">
              {suggestedPrompts.map((p) => (
                <button
                  key={p}
                  type="button"
                  className="prompt-chip"
                  onClick={() => runQuery(p, speakTypedReplies)}
                >
                  {capitalize(p)}
                </button>
              ))}
            </div>
          )}

          <form
            className="command-dock"
            onSubmit={(ev) => {
              ev.preventDefault();
              runQuery(question, speakTypedReplies);
            }}
          >
            <button
              type="button"
              className="ptt-btn"
              data-mode={voiceState}
              onClick={() => {
                if (voiceState === "thinking") {
                  cancelActiveQuery();
                  return;
                }
                void toggleListening();
              }}
              aria-pressed={voiceState === "listening"}
            >
              <span className="ptt-dot" aria-hidden="true" />
              {pttText}
            </button>
            <input
              ref={inputRef}
              className="dock-input"
              type="text"
              value={question}
              onChange={(ev) => setQuestion(ev.target.value)}
              placeholder={dynamicPlaceholder}
              aria-label={dynamicPlaceholder}
            />
            <button type="submit" className="dock-submit">
              Ask
            </button>
          </form>

          <div className="kbd-strip">
            {shortcutsEnabled && (
              <>
                <span><kbd>/</kbd>type</span>
                <span><kbd>R</kbd>read</span>
              </>
            )}
            <span><kbd>Esc</kbd>stop</span>
            <button
              type="button"
              className="kbd-toggle"
              aria-pressed={speakTypedReplies}
              onClick={() => setSpeakTypedReplies((prev) => !prev)}
            >
              Spoken replies: {speakTypedReplies ? "On" : "Off"}
            </button>
            <button
              type="button"
              className="kbd-toggle"
              aria-pressed={shortcutsEnabled}
              onClick={() => writeShortcutsEnabled(!shortcutsEnabled)}
            >
              Shortcuts: {shortcutsEnabled ? "On" : "Off"}
            </button>
            {!recognitionSupported && (
              <span>Typing only, no microphone in this browser</span>
            )}
          </div>
        </div>

        <VoiceDeck
          state={voiceState}
          getLevel={getLevel}
          subscribeLevel={subscribeLevel}
          speakerTag={speakerTag}
          caption={deckCaption}
          notice={voiceNotice}
          isError={voiceState === "error" || Boolean(voiceError)}
          line={voiceLine}
          providerMode={providerMode}
          autoSpeak={autoSpeak}
          onProviderModeChange={setProviderMode}
          onAutoSpeakChange={setAutoSpeak}
          onRetry={() => {
            void startListening();
          }}
          onFallbackToText={() => {
            clearNotice();
            setVoiceState("idle");
            inputRef.current?.focus();
          }}
          shortcutsEnabled={shortcutsEnabled}
          onReadToggle={readBriefAloud}
        />
      </section>

      {/* Live Answer Panel (always cites source updates on screen) */}
      {reply && (
        <section ref={answerCardRef} className="answer-card" aria-label="Cited answer">
          <div className="answer-top">
            <span className="answer-question">You asked “{capitalize(reply.question)}”</span>
            <button
              type="button"
              className="clear-btn"
              onClick={() => {
                setReply(null);
                setActiveItemId(null);
              }}
            >
              Dismiss
            </button>
          </div>
          <h2 className="answer-lead">{reply.lead}</h2>
          {reply.items.length > 0 && (
            <ul className="answer-items">
              {reply.items.map((line, i) => (
                <li key={i}>{line}</li>
              ))}
            </ul>
          )}
          {reply.sources.length > 0 && (
            <div className="citation-grid">
              {reply.sources.map((s, idx) => (
                <div key={`${s.update_id}-${idx}`} className="citation-item">
                  <div className="citation-meta">
                    <span>
                      #{s.update_id} · {s.employee} · {formatShortDate(s.date)}
                    </span>
                    {s.call_id ? (
                      <ActionLink
                        variant="meta"
                        arrow="right"
                        href={`/calls/${s.call_id}`}
                        srContext={`with ${s.employee} on ${formatShortDate(s.date)}`}
                      >
                        Call #{s.call_id}
                      </ActionLink>
                    ) : null}
                  </div>
                  <p className="citation-quote">“{s.quote}”</p>
                </div>
              ))}
            </div>
          )}
        </section>
      )}

      {/* Interactive Team Pulse Roster Strip — driven directly from dayUpdates */}
      {rosterPeople.length > 0 && (
        <section className="roster-strip" aria-label="Filter by engineer">
          <div className="roster-row">
            {rosterPeople.map((person) => {
              const isSelected = selectedPerson === person.name;
              return (
                <button
                  key={person.name}
                  type="button"
                  className={`avatar-pill${isSelected ? " active" : ""}`}
                  onClick={() => {
                    const next = isSelected ? null : person.name;
                    setSelectedPerson(next);
                    if (next) {
                      runQuery(`show me what ${person.firstName} said`, false);
                    } else {
                      setReply(null);
                    }
                  }}
                  aria-pressed={isSelected}
                >
                  <span
                    className="avatar-circle"
                    style={{ background: person.meta?.tone ?? "#e9e9e5" }}
                    aria-hidden="true"
                  >
                    {person.meta?.initials ?? person.firstName[0]}
                  </span>
                  <span>{person.firstName}</span>
                  <span
                    className={`avatar-dot${person.hasOpen ? " open" : ""}`}
                    aria-hidden="true"
                  />
                </button>
              );
            })}
          </div>
        </section>
      )}

      {/* Interactive Filter Bar — only renders real teams & kinds from live data */}
      <div className="section-head">
        <h2 className="section-title">
          {selectedPerson
            ? `${selectedPerson} · ${filteredInsights.length} item${filteredInsights.length === 1 ? "" : "s"}`
            : `${filteredInsights.length} open item${filteredInsights.length === 1 ? "" : "s"}`}
        </h2>
        {(selectedPerson || selectedTeam !== "all" || selectedKind !== "all" || searchText.trim()) && (
          <button
            type="button"
            className="clear-btn"
            onClick={() => {
              setSelectedPerson(null);
              setSelectedTeam("all");
              setSelectedKind("all");
              setSearchText("");
            }}
          >
            Reset filters
          </button>
        )}
      </div>

      <div className="filter-bar">
        <div className="filter-pills">
          <FilterPillGroup
            label="Filter by kind"
            items={[
              {
                id: "all",
                label: "All",
                count: dedupedInsights.length,
                pressed: selectedTeam === "all" && selectedKind === "all",
                onToggle: () => {
                  setSelectedTeam("all");
                  setSelectedKind("all");
                },
              },
              ...availableKinds.map(({ kind, count }) => ({
                id: kind,
                label: formatLabel(kind),
                count,
                pressed: selectedKind === kind,
                onToggle: () => setSelectedKind(selectedKind === kind ? "all" : kind),
              })),
            ]}
          />
          {availableTeams.length > 0 && (
            <>
              <span className="filter-sep" aria-hidden="true" />
              <FilterPillGroup
                label="Filter by team"
                items={availableTeams.map(({ name, count }) => ({
                  id: name,
                  label: name,
                  count,
                  pressed: selectedTeam === name,
                  onToggle: () => setSelectedTeam(selectedTeam === name ? "all" : name),
                }))}
              />
            </>
          )}
        </div>

        <input
          type="search"
          className="filter-search"
          value={searchText}
          onChange={(ev) => setSearchText(ev.target.value)}
          placeholder="Filter"
          aria-label="Filter items"
        />
      </div>

      {/* Interactive Brief Card Grid */}
      {visibleInsights.length === 0 ? (
        <div className="empty-box">
          No items match these filters on {formatShortDate(date)}
        </div>
      ) : (
        <div className="brief-grid">
          {visibleInsights.map((item, idx) => {
            const isReading = activeItemId === item.id && voiceState === "speaking";
            const isDimmed = Boolean(activeItemId) && activeItemId !== item.id && voiceState === "speaking";
            const teamLabel = item.employees.map((n) => empMeta[n]?.team).find(Boolean);
            const firstQuote = item.evidence[0]?.quote;
            const href = `/items/${item.id}?date=${encodeURIComponent(date)}`;

            return (
              <article
                key={`${item.id}-${idx}`}
                className={`brief-card${isReading ? " is-reading" : ""}${isDimmed ? " is-dimmed" : ""}`}
              >
                <div className="brief-card-main">
                  <div className="brief-card-top">
                    <Tag tone={severityTone(item.severity)}>{capitalize(item.severity)}</Tag>
                    <span>{formatLabel(item.kind)}</span>
                    {teamLabel ? <span className="brief-team">· {teamLabel}</span> : null}
                  </div>

                  <h3 className="brief-card-title">
                    <Link href={href}>{cleanTitle(item.title)}</Link>
                  </h3>

                  <p className="brief-card-quote">
                    <span>{firstQuote ? `“${firstQuote}”` : humanizeDates(item.body)}</span>
                  </p>
                </div>

                <div className="brief-card-foot">
                  <button
                    type="button"
                    className="play-btn"
                    onClick={() => readSingleItem(item)}
                    aria-label={`${isReading ? "Playing" : "Listen to"} ${cleanTitle(item.title)}`}
                  >
                    {isReading ? (
                      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
                        <rect x="6" y="6" width="12" height="12" rx="1.5" />
                      </svg>
                    ) : (
                      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" aria-hidden="true">
                        <path d="M7 4.5v15l12.5-7.5L7 4.5z" />
                      </svg>
                    )}
                    {isReading ? "Playing" : "Listen"}
                  </button>
                  <ActionLink
                    href={href}
                    variant="card"
                    arrow="right"
                    srContext={`for ${cleanTitle(item.title)}`}
                  >
                    {item.evidence.length} quote{item.evidence.length === 1 ? "" : "s"}
                  </ActionLink>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {hiddenCount > 0 && (
        <button
          type="button"
          className="expand-btn"
          onClick={() => setShowAll(true)}
        >
          Show {hiddenCount} more item{hiddenCount === 1 ? "" : "s"} →
        </button>
      )}
    </div>
  );
}
