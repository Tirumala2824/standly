import Link from "next/link";
import { formatLabel, formatShortDate } from "@/lib/brief";
import type { Insight, ReviewDecision } from "@/lib/types";
import EvidenceQuotes from "./Evidence";
import { STATE_LABEL } from "@/lib/labels";
import ReviewControls from "./ReviewControls";
import { Tag, severityTone } from "./Tags";

export function StateChip({ state }: { state: Insight["state"] }) {
  const s = state ?? "open";
  return (
    <span className="state-chip" data-state={s}>
      {STATE_LABEL[s]}
    </span>
  );
}

function defaultQuestion(i: Insight): string {
  if (i.kind === "ambiguous_dependency" && i.candidates?.length) return `When you mentioned someone earlier, did you mean ${i.candidates.join(" or ")}?`;
  if (i.kind === "recurring_blocker") return "This blocker has come up on several days. Who has been asked about it, and what would unblock it?";
  if (i.kind === "one_way_dependency") return `Are you still waiting on ${i.employees[1] ?? "them"} for this, and do they know?`;
  if (i.kind === "delayed_commitment") return "Is there anything in the way of this one, and is the expected date still right?";
  return "Can you tell us where this stands?";
}

export default function InsightCard({
  insight,
  date,
  canReview,
  callByUpdate,
  quoteLimit = 2,
  selectable = false,
  selected = false,
  onToggleSelect,
  onDecisionSaved,
}: {
  insight: Insight;
  date: string;
  canReview: boolean;
  callByUpdate?: Map<number, number | null | undefined>;
  quoteLimit?: number;
  selectable?: boolean;
  selected?: boolean;
  onToggleSelect?: (id: string) => void;
  onDecisionSaved?: (insightId: string, decision: ReviewDecision) => void;
}) {
  const href = `/items/${insight.id}?date=${encodeURIComponent(date)}`;
  return (
    <article
      className="insight-card"
      data-severity={insight.severity}
      data-selected={selected ? "true" : undefined}
      aria-labelledby={`ins-${insight.id}`}
    >
      <div className="insight-top">
        {selectable ? (
          <label className="select-check">
            <input
              type="checkbox"
              checked={selected}
              onChange={() => onToggleSelect?.(insight.id)}
              aria-label={`Select insight: ${insight.title}`}
            />
          </label>
        ) : null}
        <Tag tone={severityTone(insight.severity)}>{formatLabel(insight.severity)}</Tag>
        <span>{formatLabel(insight.kind)}</span>
        <StateChip state={insight.state} />
        {insight.is_new ? <span className="new-chip">NEW TODAY</span> : null}
        {insight.new_evidence_since_review ? <span className="new-chip">NEW EVIDENCE</span> : null}
        {insight.first_seen_date && !insight.is_new ? <span>since {formatShortDate(insight.first_seen_date)}</span> : null}
      </div>
      <h3 className="insight-title" id={`ins-${insight.id}`}>
        <Link href={href}>{insight.title}</Link>
      </h3>
      <p className="insight-body">{insight.body}</p>
      {insight.edited_summary ? <p className="insight-edited">Lead&apos;s reading: {insight.edited_summary}</p> : null}
      <EvidenceQuotes evidence={insight.evidence} callByUpdate={callByUpdate} limit={quoteLimit} />
      <p className="next-step">
        <strong>Suggested next step:</strong> {insight.recommended_action} <span className="cell-muted">Advisory only.</span>
      </p>
      <ReviewControls
        insightId={insight.id}
        date={date}
        state={insight.state ?? "open"}
        canReview={canReview}
        kind={insight.kind}
        defaultQuestion={defaultQuestion(insight)}
        onDecisionSaved={onDecisionSaved ? (decision) => onDecisionSaved(insight.id, decision) : undefined}
      />
    </article>
  );
}
