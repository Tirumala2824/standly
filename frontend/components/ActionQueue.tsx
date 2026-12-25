"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import { formatLabel } from "@/lib/brief";
import type { Action } from "@/lib/types";

const KIND_LABEL: Record<Action["kind"], string> = {
  coordinate_sync: "Coordination sync",
  follow_up_question: "Question for next call",
  relay_eta: "Relay an ETA",
};

/** Proposed follow-ups wait here. Approving does exactly what `executes` says, nothing more (rule 5). */
export default function ActionQueue({ actions, canDecide, date }: { actions: Action[]; canDecide: boolean; date: string }) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [error, setError] = useState<string | null>(null);

  if (actions.length === 0) {
    return <div className="empty-box">Nothing waiting for approval.</div>;
  }

  const decide = (id: number, decision: "approved" | "rejected") =>
    start(async () => {
      setError(null);
      const res = await postJSON(`/api/actions/${id}/decision`, { decision });
      if (!res.ok) setError(errorText(res.data, "Could not save the decision"));
      router.refresh();
    });

  return (
    <>
      <ul className="side-list">
        {actions.map((a) => (
          <li key={a.id}>
            <div className="side-row">
              <div>
                <span className="side-title">{KIND_LABEL[a.kind]}</span>
                <span className="side-sub">
                  {formatLabel(a.state)}
                  {a.decided_by ? ` by ${a.decided_by}` : ""}
                  {a.target_name ? ` · for ${a.target_name}` : ""}
                </span>
              </div>
              {a.insight_id ? (
                <Link className="cell-muted" href={`/items/${a.insight_id}?date=${encodeURIComponent(date)}`}>
                  Evidence →
                </Link>
              ) : null}
            </div>
            <p style={{ margin: "6px 0 0" }}>{a.description}</p>
            <span className="explain">{a.executes}</span>
            {canDecide && a.state === "proposed" ? (
              <div className="side-actions">
                <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={() => decide(a.id, "approved")}>
                  Approve
                </button>
                <button type="button" className="btn-ghost btn-sm" disabled={pending} onClick={() => decide(a.id, "rejected")}>
                  Reject
                </button>
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      {error && <div className="msg err" role="alert">{error}</div>}
    </>
  );
}
