"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import ActionLink from "@/components/ActionLink";
import RowActionButton from "@/components/RowActionButton";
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
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (actions.length === 0) {
    return <div className="empty-box">Nothing waiting for approval.</div>;
  }

  const decide = (id: number, decision: "approved" | "rejected") => {
    setPendingKey(`${id}:${decision}`);
    start(async () => {
      setError(null);
      const res = await postJSON(`/api/actions/${id}/decision`, { decision });
      if (!res.ok) setError(errorText(res.data, "Could not save the decision"));
      setPendingKey(null);
      router.refresh();
    });
  };

  return (
    <>
      <ul className="side-list">
        {actions.map((a) => {
          const kindLabel = KIND_LABEL[a.kind];
          const actionContext = a.target_name ? `${kindLabel} for ${a.target_name}` : kindLabel;
          const evidenceContext = a.target_name ? `for ${kindLabel} (${a.target_name})` : `for ${kindLabel}`;
          return (
            <li key={a.id}>
              <div className="side-row">
                <div>
                  <span className="side-title">{kindLabel}</span>
                  <span className="side-sub">
                    {formatLabel(a.state)}
                    {a.decided_by ? ` by ${a.decided_by}` : ""}
                    {a.target_name ? ` · for ${a.target_name}` : ""}
                  </span>
                </div>
                {a.insight_id ? (
                  <ActionLink
                    variant="muted"
                    arrow="right"
                    href={`/items/${a.insight_id}?date=${encodeURIComponent(date)}`}
                    srContext={evidenceContext}
                  >
                    Evidence
                  </ActionLink>
                ) : null}
              </div>
              <p style={{ margin: "6px 0 0" }}>{a.description}</p>
              <span className="explain">{a.executes}</span>
              {canDecide && a.state === "proposed" ? (
                <div className="side-actions">
                  <RowActionButton
                    variant="ink"
                    entityContext={actionContext}
                    pending={pending && pendingKey === `${a.id}:approved`}
                    pendingLabel="Approving"
                    disabled={pending}
                    onClick={() => decide(a.id, "approved")}
                  >
                    Approve
                  </RowActionButton>
                  <RowActionButton
                    variant="ghost"
                    entityContext={actionContext}
                    pending={pending && pendingKey === `${a.id}:rejected`}
                    pendingLabel="Rejecting"
                    disabled={pending}
                    onClick={() => decide(a.id, "rejected")}
                  >
                    Reject
                  </RowActionButton>
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>
      {error && <div className="msg err" role="alert">{error}</div>}
    </>
  );
}
