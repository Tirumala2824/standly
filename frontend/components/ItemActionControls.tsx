"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { postJSON } from "@/lib/api";
import type { DismissReason, InsightReview, ReviewDecision } from "@/lib/types";
import { Tag, type Tone } from "./Tags";

const REASONS: { value: DismissReason; label: string }[] = [
  { value: "not_a_dependency", label: "Not a real dependency" },
  { value: "already_resolved", label: "Already resolved" },
  { value: "wrong_person", label: "Wrong person matched" },
  { value: "duplicate", label: "Duplicate of another item" },
  { value: "other", label: "Other" },
];

const DECISION_TEXT: Record<ReviewDecision, string> = {
  accepted: "Accepted",
  deferred: "Deferred",
  dismissed: "Dismissed",
};

const DECISION_TONE: Record<ReviewDecision, Tone> = {
  accepted: "pos",
  deferred: "warn",
  dismissed: "quiet",
};

type Props = {
  insightId: string;
  date: string;
  actionText: string;
  review: InsightReview | null;
  canReview: boolean;
};

export default function ItemActionControls({ insightId, date, actionText, review, canReview }: Props) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [dismissing, setDismissing] = useState(false);
  const [reason, setReason] = useState<DismissReason>("not_a_dependency");
  const [error, setError] = useState<string | null>(null);

  const submit = (decision: ReviewDecision) =>
    start(async () => {
      setError(null);
      const res = await postJSON(`/api/insights/${encodeURIComponent(insightId)}/review`, {
        decision,
        as_of: date,
        reason: decision === "dismissed" ? reason : null,
      });
      if (!res.ok) {
        setError(res.status === 403 ? "Reviewing needs Tech Lead permission" : "Could not save the review");
        return;
      }
      setDismissing(false);
      router.refresh();
    });

  return (
    <div className="step-panel">
      <span className="step-label">Next step</span>
      <p>{actionText}</p>

      {canReview && (
        <div className="step-btns">
          <button type="button" className="btn-ink" disabled={pending} onClick={() => submit("accepted")}
            aria-pressed={review?.decision === "accepted"}>
            Accept
          </button>
          <button type="button" className="btn-ghost" disabled={pending} onClick={() => submit("deferred")}
            aria-pressed={review?.decision === "deferred"}>
            Not now
          </button>
          <button type="button" className="btn-ghost" disabled={pending} onClick={() => setDismissing((v) => !v)}
            aria-expanded={dismissing} aria-pressed={review?.decision === "dismissed"}>
            Dismiss…
          </button>
        </div>
      )}

      {canReview && dismissing && (
        <div className="step-btns">
          <label>
            Reason
            <select value={reason} onChange={(e) => setReason(e.target.value as DismissReason)} disabled={pending}>
              {REASONS.map((r) => (
                <option key={r.value} value={r.value}>
                  {r.label}
                </option>
              ))}
            </select>
          </label>
          <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={() => submit("dismissed")}>
            {pending ? "Saving…" : "Confirm dismiss"}
          </button>
        </div>
      )}

      {review ? (
        <div className="decision-banner" role="status">
          <Tag tone={DECISION_TONE[review.decision]}>{DECISION_TEXT[review.decision]}</Tag>
          <span>
            by {review.reviewer_name}
            {review.reason ? ` · ${REASONS.find((r) => r.value === review.reason)?.label ?? review.reason}` : ""}
            {" · "}advisory only, nothing was sent to anyone
          </span>
        </div>
      ) : (
        <div className="decision-banner" role="status">
          {canReview ? "Not reviewed yet · your decision is saved and tunes future alerts" : "Waiting for Tech Lead review"}
        </div>
      )}
      {error && <div className="msg err">{error}</div>}
    </div>
  );
}
