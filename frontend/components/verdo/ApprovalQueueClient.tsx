"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { decideApprovalAction } from "@/app/approvals/actions";
import type { ApprovalItem } from "@/lib/seed";
import EvidenceLink from "./EvidenceLink";
import StatusTag, { formatStatusLabel } from "./StatusTag";

function formatTonnesClient(value: number): string {
  return `${new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 }).format(value)} tCO2e`;
}

function formatUsdClient(value: number): string {
  return new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: 0,
  }).format(value);
}

export default function ApprovalQueueClient({ items }: { items: ApprovalItem[] }) {
  const router = useRouter();
  const [confirming, setConfirming] = useState<{ id: string; decision: "approved" | "held" } | null>(null);
  const [note, setNote] = useState("");
  const [announcement, setAnnouncement] = useState<{ text: string; auditId?: string } | null>(null);
  const [isPending, startTransition] = useTransition();

  function beginDecision(id: string, decision: "approved" | "held") {
    setConfirming({ id, decision });
    setNote("");
  }

  function handleConfirm(id: string, decision: "approved" | "held") {
    startTransition(async () => {
      const res = await decideApprovalAction(id, decision, note);
      setAnnouncement({ text: res.message, auditId: res.auditId });
      setConfirming(null);
      setNote("");
      router.refresh();
    });
  }

  return (
    <div>
      <div
        role="status"
        aria-live="polite"
        aria-atomic="true"
        className={announcement ? "live-banner" : "sr-only"}
      >
        {announcement ? (
          <>
            <span>{announcement.text}</span>{" "}
            {announcement.auditId ? (
              <Link href="/audit">View in audit log ({announcement.auditId})</Link>
            ) : null}
          </>
        ) : (
          ""
        )}
      </div>

      <div className="approval-list">
        {items.map((item) => {
          const isConfirmingThis = confirming?.id === item.id;
          return (
            <article key={item.id} className="approval-card" data-risk={item.riskLevel}>
              <div className="approval-card-head">
                <div>
                  <div className="context-tags">
                    <span className="mono">{item.id}</span>
                    <StatusTag status={item.status} />
                    <StatusTag status={item.riskLevel}>
                      {formatStatusLabel(item.riskLevel)} risk
                    </StatusTag>
                    <StatusTag tone="quiet">{formatStatusLabel(item.kind)}</StatusTag>
                  </div>
                  <h2 className="approval-card-title" style={{ marginTop: 8 }}>
                    {item.title}
                  </h2>
                </div>
                <div className="compact-right">
                  <EvidenceLink
                    evidenceId={item.evidenceId}
                    context={`${item.id} volume`}
                    showId
                  >
                    {formatTonnesClient(item.tonnes)}
                  </EvidenceLink>
                  <EvidenceLink
                    evidenceId={item.evidenceId}
                    context={`${item.id} value`}
                  >
                    {formatUsdClient(item.valueUsd)}
                  </EvidenceLink>
                </div>
              </div>

              <p style={{ margin: 0, color: "var(--ink-2)" }}>{item.summary}</p>

              <div className="approval-meta-row">
                <span>
                  Counterparty: <strong>{item.counterparty}</strong>
                </span>
                <span>
                  Target: <span className="mono">{item.targetId}</span>
                </span>
                <span>Requestor: {item.requestor}</span>
                <span>Due: {item.dueBy}</span>
              </div>

              {item.status === "pending" ? (
                isConfirmingThis && confirming ? (
                  <div className="approval-confirm-box" role="region" aria-label={`Confirm ${confirming.decision} for ${item.id}`}>
                    <label htmlFor={`note-${item.id}`} style={{ fontSize: 13, fontWeight: 500 }}>
                      Audit note for {confirming.decision === "approved" ? "approval" : "hold"} ({item.id})
                    </label>
                    <input
                      id={`note-${item.id}`}
                      type="text"
                      value={note}
                      onChange={(e) => setNote(e.target.value)}
                      placeholder="Optional desk review note recorded in immutable audit log"
                    />
                    <div className="form-actions">
                      <button
                        type="button"
                        className="btn-ink btn-sm"
                        disabled={isPending}
                        onClick={() => handleConfirm(item.id, confirming.decision)}
                      >
                        {isPending
                          ? "Recording..."
                          : confirming.decision === "approved"
                            ? `Confirm approval of ${item.targetId}`
                            : `Confirm hold on ${item.targetId}`}
                      </button>
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        disabled={isPending}
                        onClick={() => setConfirming(null)}
                      >
                        Cancel
                      </button>
                    </div>
                  </div>
                ) : (
                  <div className="form-actions">
                    <button
                      type="button"
                      className="btn-ink btn-sm"
                      onClick={() => beginDecision(item.id, "approved")}
                    >
                      Approve {item.targetId}
                    </button>
                    <button
                      type="button"
                      className="btn-ghost btn-sm"
                      onClick={() => beginDecision(item.id, "held")}
                    >
                      Place hold on {item.targetId}
                    </button>
                    <EvidenceLink evidenceId={item.evidenceId} context={`evidence packet for ${item.id}`}>
                      Inspect evidence {item.evidenceId}
                    </EvidenceLink>
                  </div>
                )
              ) : (
                <div className="approval-meta-row">
                  <span>
                    Decided by <strong>{item.decidedBy}</strong> at {item.decidedAt}
                  </span>
                  {item.decisionNote ? <span>Note: {item.decisionNote}</span> : null}
                </div>
              )}
            </article>
          );
        })}
      </div>
    </div>
  );
}
