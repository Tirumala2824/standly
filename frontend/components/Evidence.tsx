import ActionLink from "@/components/ActionLink";
import { formatShortDate } from "@/lib/brief";
import type { Evidence } from "@/lib/types";

/** Source quotes for an insight. Every quote links to the update (and call) it came from (rule 1). */
export default function EvidenceQuotes({
  evidence,
  callByUpdate,
  limit,
}: {
  evidence: Evidence[];
  callByUpdate?: Map<number, number | null | undefined>;
  limit?: number;
}) {
  const shown = typeof limit === "number" ? evidence.slice(0, limit) : evidence;
  return (
    <ul className="quote-list" aria-label="Source updates">
      {shown.map((e, i) => {
        const callId = e.call_id ?? callByUpdate?.get(e.update_id);
        const dateLabel = formatShortDate(e.update_date);
        return (
          <li key={`${e.update_id}-${i}`}>
            <span className="quote-meta">
              {callId ? (
                <ActionLink
                  variant="meta"
                  href={`/calls/${callId}`}
                  srContext={`update from ${e.employee} on ${dateLabel}`}
                >
                  #{e.update_id}
                </ActionLink>
              ) : (
                `#${e.update_id}`
              )}{" "}
              · {e.employee.split(" ")[0]} · {dateLabel}
            </span>
            <span className="quote-text">“{e.quote}”</span>
          </li>
        );
      })}
      {typeof limit === "number" && evidence.length > limit ? (
        <li>
          <span className="quote-meta">+{evidence.length - limit}</span>
          <span className="quote-text cell-muted">more source update{evidence.length - limit === 1 ? "" : "s"}</span>
        </li>
      ) : null}
    </ul>
  );
}
