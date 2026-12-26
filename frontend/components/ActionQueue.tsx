"use client";

import Link from "next/link";
import { useState, useTransition } from "react";
import ActionLink from "@/components/ActionLink";
import { EvidenceLink } from "@/components/Evidence";
import RowActionButton from "@/components/RowActionButton";
import { formatLabel } from "@/lib/brief";
import {
  decideApproval,
  decideStandlyAction,
  useLedger,
  type AuditLogEntry,
  type LedgerApproval,
} from "@/lib/data";
import type { Action } from "@/lib/types";

const STANDLY_KIND_LABEL: Record<Action["kind"], string> = {
  coordinate_sync: "Coordination sync",
  follow_up_question: "Question for next call",
  relay_eta: "Relay an ETA",
};

const LEDGER_KIND_LABEL: Record<LedgerApproval["kind"], string> = {
  retirement_request: "B2B Retirement",
  batch_allocation: "Batch Allocation",
  mrv_signoff: "MRV Sign-off",
  emissions_adjustment: "Emissions Adjustment",
};

type ActionQueueProps =
  | {
      mode: "ledger";
      approvals?: LedgerApproval[];
      canDecide?: boolean;
      actor?: string;
      actions?: never;
      date?: never;
    }
  | {
      mode?: "standly";
      actions: Action[];
      canDecide: boolean;
      date: string;
      actor?: string;
      approvals?: never;
    };

/**
 * Approval queue backed by the synthetic ledger store in `frontend/lib/data.ts`.
 * Every approval or rejection appends an immutable AuditLogEntry and never calls `/api/actions/...`.
 */
export default function ActionQueue(props: ActionQueueProps) {
  const ledger = useLedger();
  const [pending, start] = useTransition();
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [lastAudit, setLastAudit] = useState<AuditLogEntry | null>(null);

  if (props.mode === "ledger") {
    const items = props.approvals ?? ledger.approvals;
    const canDecide = props.canDecide ?? true;

    if (items.length === 0) {
      return <div className="empty-box">Nothing waiting for approval in the synthetic ledger.</div>;
    }

    const decide = (id: string, decision: "approved" | "rejected") => {
      setPendingKey(`${id}:${decision}`);
      start(() => {
        setError(null);
        const res = decideApproval({ id, decision, actor: props.actor });
        if (!res.ok) {
          setError(res.error);
        } else {
          setLastAudit(res.auditEntry);
        }
        setPendingKey(null);
      });
    };

    return (
      <>
        {lastAudit && (
          <div className="msg ok audit-confirm" role="status" aria-live="polite">
            <span>
              Recorded <strong className="mono">{lastAudit.id}</strong> ({lastAudit.action}{" "}
              <code className="mono">{lastAudit.entityId}</code>).{" "}
            </span>
            <Link href={`/verdo/audit?entry=${encodeURIComponent(lastAudit.id)}`} className="audit-confirm-link">
              Inspect audit entry →
            </Link>
          </div>
        )}
        <ul className="side-list">
          {items.map((item) => {
            const kindLabel = LEDGER_KIND_LABEL[item.kind];
            const actionContext = `${item.title} (${item.entityId})`;
            return (
              <li key={item.id}>
                <div className="side-row">
                  <div>
                    <span className="side-title">{item.title}</span>
                    <span className="side-sub">
                      <span className="mono">{item.entityId}</span> · {kindLabel} ·{" "}
                      <span className="ledger-status" data-status={item.status}>
                        {formatLabel(item.status)}
                      </span>
                      {item.decidedBy ? ` by ${item.decidedBy}` : ` · requested by ${item.requestedBy}`}
                    </span>
                  </div>
                  {item.amountTco2e !== undefined ? (
                    <span className="mono approval-amount">{item.amountTco2e.toLocaleString("en-US")} tCO2e</span>
                  ) : null}
                </div>
                <p style={{ margin: "6px 0 0" }}>{item.description}</p>
                <span className="explain">{item.executes}</span>
                {item.evidenceIds.length > 0 && (
                  <div className="approval-evidence-row" aria-label="Linked evidence">
                    {item.evidenceIds.map((evId) => (
                      <EvidenceLink key={evId} evidenceId={evId} variant="pill">
                        {evId}
                      </EvidenceLink>
                    ))}
                  </div>
                )}
                {canDecide && item.status === "proposed" ? (
                  <div className="side-actions">
                    <RowActionButton
                      variant="ink"
                      entityContext={actionContext}
                      pending={pending && pendingKey === `${item.id}:approved`}
                      pendingLabel="Approving"
                      disabled={pending}
                      onClick={() => decide(item.id, "approved")}
                    >
                      Approve
                    </RowActionButton>
                    <RowActionButton
                      variant="ghost"
                      entityContext={actionContext}
                      pending={pending && pendingKey === `${item.id}:rejected`}
                      pendingLabel="Rejecting"
                      disabled={pending}
                      onClick={() => decide(item.id, "rejected")}
                    >
                      Reject
                    </RowActionButton>
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
        {error && (
          <div className="msg err" role="alert">
            {error}
          </div>
        )}
      </>
    );
  }

  const { actions, canDecide, date } = props;

  if (actions.length === 0) {
    return <div className="empty-box">Nothing waiting for approval.</div>;
  }

  const decideStandly = (a: Action, decision: "approved" | "rejected") => {
    setPendingKey(`${a.id}:${decision}`);
    start(() => {
      setError(null);
      const res = decideStandlyAction({
        id: a.id,
        decision,
        beforeStatus: a.state,
        description: a.description,
        targetName: a.target_name,
        insightId: a.insight_id,
        actor: props.actor,
      });
      if (!res.ok) {
        setError(res.error);
      } else {
        setLastAudit(res.auditEntry);
      }
      setPendingKey(null);
    });
  };

  return (
    <>
      {lastAudit && (
        <div className="msg ok audit-confirm" role="status" aria-live="polite">
          <span>
            Recorded <strong className="mono">{lastAudit.id}</strong> in synthetic ledger.{" "}
          </span>
          <Link href={`/verdo/audit?entry=${encodeURIComponent(lastAudit.id)}`} className="audit-confirm-link">
            Inspect audit entry →
          </Link>
        </div>
      )}
      <ul className="side-list">
        {actions.map((a) => {
          const override = ledger.standlyActionStatuses[String(a.id)];
          const effectiveState = override ? override.state : a.state;
          const effectiveDecidedBy = override ? override.decidedBy : a.decided_by;
          const kindLabel = STANDLY_KIND_LABEL[a.kind];
          const actionContext = a.target_name ? `${kindLabel} for ${a.target_name}` : kindLabel;
          const evidenceContext = a.target_name ? `for ${kindLabel} (${a.target_name})` : `for ${kindLabel}`;
          return (
            <li key={a.id}>
              <div className="side-row">
                <div>
                  <span className="side-title">{kindLabel}</span>
                  <span className="side-sub">
                    {formatLabel(effectiveState)}
                    {effectiveDecidedBy ? ` by ${effectiveDecidedBy}` : ""}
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
              {canDecide && effectiveState === "proposed" ? (
                <div className="side-actions">
                  <RowActionButton
                    variant="ink"
                    entityContext={actionContext}
                    pending={pending && pendingKey === `${a.id}:approved`}
                    pendingLabel="Approving"
                    disabled={pending}
                    onClick={() => decideStandly(a, "approved")}
                  >
                    Approve
                  </RowActionButton>
                  <RowActionButton
                    variant="ghost"
                    entityContext={actionContext}
                    pending={pending && pendingKey === `${a.id}:rejected`}
                    pendingLabel="Rejecting"
                    disabled={pending}
                    onClick={() => decideStandly(a, "rejected")}
                  >
                    Reject
                  </RowActionButton>
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>
      {error && (
        <div className="msg err" role="alert">
          {error}
        </div>
      )}
    </>
  );
}
