"use client";

import { useRouter } from "next/navigation";
import { useEffect, useRef, useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { DismissReason, InsightState, ReviewDecision } from "@/lib/types";
import { useDisclosureFocus } from "@/lib/useDisclosureFocus";

const REASONS: { value: DismissReason; label: string }[] = [
  { value: "not_a_dependency", label: "Not a real dependency" },
  { value: "not_a_blocker", label: "Not actually a blocker" },
  { value: "wrong_person", label: "Wrong person matched" },
  { value: "wrong_commitment", label: "Wrong commitment matched" },
  { value: "already_resolved", label: "Already resolved" },
  { value: "duplicate", label: "Duplicate of another item" },
  { value: "wrong_recommendation", label: "Recommendation is wrong" },
  { value: "other", label: "Other" },
];

type Mode = null | "dismiss" | "ask" | "edit";

/** Human decision on an insight (rule 5). Saving records a label; nothing is sent to anyone. */
export default function ReviewControls({
  insightId,
  date,
  state,
  canReview,
  kind,
  defaultQuestion,
}: {
  insightId: string;
  date: string;
  state: InsightState;
  canReview: boolean;
  kind: string;
  defaultQuestion?: string;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [mode, setMode] = useState<Mode>(null);
  const [reason, setReason] = useState<DismissReason>(kind.includes("dependency") ? "not_a_dependency" : "not_a_blocker");
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);

  const askBtnRef = useRef<HTMLButtonElement>(null);
  const editBtnRef = useRef<HTMLButtonElement>(null);
  const dismissBtnRef = useRef<HTMLButtonElement>(null);
  const formRef = useRef<HTMLDivElement>(null);
  const dismissFieldRef = useRef<HTMLSelectElement>(null);
  const askFieldRef = useRef<HTMLTextAreaElement>(null);
  const editFieldRef = useRef<HTMLTextAreaElement>(null);
  const lastModeRef = useRef<Exclude<Mode, null> | null>(null);

  useEffect(() => {
    if (mode !== null) {
      lastModeRef.current = mode;
    }
  }, [mode]);

  useDisclosureFocus({
    open: canReview && mode !== null,
    openKey: mode,
    pending,
    containerRef: formRef,
    initialFocus: () => {
      if (mode === "dismiss") return dismissFieldRef.current;
      if (mode === "ask") return askFieldRef.current;
      if (mode === "edit") return editFieldRef.current;
      return null;
    },
    returnFocus: () => {
      const m = lastModeRef.current;
      if (m === "ask") return askBtnRef.current;
      if (m === "edit") return editBtnRef.current;
      if (m === "dismiss") return dismissBtnRef.current;
      return null;
    },
    onClose: () => setMode(null),
  });

  if (!canReview) {
    return <p className="explain">Reviewing needs a Tech Lead or manager role.</p>;
  }

  const submit = (decision: ReviewDecision, extra: Record<string, unknown> = {}) =>
    start(async () => {
      setError(null);
      const res = await postJSON(`/api/insights/${encodeURIComponent(insightId)}/review`, { decision, as_of: date, ...extra });
      if (!res.ok) {
        setError(errorText(res.data, "Could not save the review"));
        return;
      }
      setMode(null);
      setText("");
      router.refresh();
    });

  const toggle = (m: Mode) => {
    setMode((cur) => (cur === m ? null : m));
    setText(m === "ask" ? defaultQuestion ?? "" : "");
  };

  return (
    <div>
      <div className="review-bar" role="group" aria-label="Review this insight">
        <button type="button" className="btn-ink" disabled={pending} aria-pressed={state === "accepted"} onClick={() => submit("accepted")}>
          Accept
        </button>
        <button type="button" className="btn-ghost" disabled={pending} aria-pressed={state === "resolved"} onClick={() => submit("resolved")}>
          Mark resolved
        </button>
        <button ref={askBtnRef} type="button" className="btn-ghost" disabled={pending} aria-expanded={mode === "ask"} onClick={() => toggle("ask")}>
          Ask on next call
        </button>
        <button type="button" className="btn-ghost" disabled={pending} aria-pressed={state === "deferred"} onClick={() => submit("deferred")}>
          Not now
        </button>
        <button ref={editBtnRef} type="button" className="btn-ghost" disabled={pending} aria-expanded={mode === "edit"} onClick={() => toggle("edit")}>
          Edit
        </button>
        <button ref={dismissBtnRef} type="button" className="btn-ghost" disabled={pending} aria-expanded={mode === "dismiss"} onClick={() => toggle("dismiss")}>
          Dismiss…
        </button>
      </div>

      {mode === "dismiss" && (
        <div ref={formRef} className="review-form">
          <label className="field-label">
            Why is this wrong? This label tunes future alerts.
            <select ref={dismissFieldRef} value={reason} onChange={(e) => setReason(e.target.value as DismissReason)} disabled={pending}>
              {REASONS.map((r) => (
                <option key={r.value} value={r.value}>
                  {r.label}
                </option>
              ))}
            </select>
          </label>
          <input placeholder="Optional note" value={text} onChange={(e) => setText(e.target.value)} maxLength={300} aria-label="Note" />
          <div>
            <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={() => submit("dismissed", { reason, note: text || null })}>
              {pending ? "Saving…" : "Dismiss"}
            </button>
          </div>
        </div>
      )}

      {mode === "ask" && (
        <div ref={formRef} className="review-form">
          <label className="field-label">
            Neutral question for the engineer&apos;s next Standly call
            <textarea ref={askFieldRef} rows={2} value={text} onChange={(e) => setText(e.target.value)} maxLength={300} />
          </label>
          <span className="explain">Your request counts as approval. It is asked once, on the next call, and nothing else is sent.</span>
          <div>
            <button type="button" className="btn-ink btn-sm" disabled={pending || !text.trim()} onClick={() => submit("clarification_requested", { note: text })}>
              {pending ? "Saving…" : "Queue question"}
            </button>
          </div>
        </div>
      )}

      {mode === "edit" && (
        <div ref={formRef} className="review-form">
          <label className="field-label">
            Your interpretation (shown on the card, the AI text is kept for comparison)
            <textarea ref={editFieldRef} rows={3} value={text} onChange={(e) => setText(e.target.value)} maxLength={500} />
          </label>
          <div>
            <button type="button" className="btn-ink btn-sm" disabled={pending || !text.trim()} onClick={() => submit("edited", { edited_summary: text })}>
              {pending ? "Saving…" : "Save interpretation"}
            </button>
          </div>
        </div>
      )}
      {error && <div className="msg err" role="alert">{error}</div>}
    </div>
  );
}
