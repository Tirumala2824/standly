"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import ActionLink from "@/components/ActionLink";
import { formatShortDate } from "@/lib/brief";
import { useLedger, type EvidenceDomain, type EvidenceRecord } from "@/lib/data";
import type { Evidence } from "@/lib/types";

const DOMAIN_LABEL: Record<EvidenceDomain, string> = {
  emissions: "Emissions",
  credit_batch: "Credit Batch",
  order: "B2B Order",
  retirement: "Retirement",
  mrv_round: "MRV Round",
};

type EvidenceContextValue = {
  activeId: string | null;
  openEvidence: (evidenceId: string, trigger?: HTMLElement | null) => void;
  closeEvidence: () => void;
};

const EvidenceContext = createContext<EvidenceContextValue | null>(null);

export function useEvidenceDrawer(): EvidenceContextValue | null {
  return useContext(EvidenceContext);
}

/**
 * Provides a shared keyboard-accessible EvidenceDrawer across a Verdo screen.
 * Opening any nested EvidenceLink displays the record and restores focus on Escape/Close.
 */
export function EvidenceProvider({ children }: { children: ReactNode }) {
  const [activeId, setActiveId] = useState<string | null>(null);
  const triggerRef = useRef<HTMLElement | null>(null);

  const openEvidence = useCallback((evidenceId: string, trigger?: HTMLElement | null) => {
    if (trigger) {
      triggerRef.current = trigger;
    } else if (typeof document !== "undefined" && document.activeElement instanceof HTMLElement) {
      triggerRef.current = document.activeElement;
    }
    setActiveId(evidenceId);
  }, []);

  const closeEvidence = useCallback(() => {
    setActiveId(null);
    const el = triggerRef.current;
    if (el && typeof window !== "undefined") {
      window.requestAnimationFrame(() => {
        el.focus();
      });
    }
  }, []);

  return (
    <EvidenceContext.Provider value={{ activeId, openEvidence, closeEvidence }}>
      {children}
      <EvidenceDrawer
        evidenceId={activeId}
        onClose={closeEvidence}
        onSelectEvidence={(id) => setActiveId(id)}
      />
    </EvidenceContext.Provider>
  );
}

/**
 * Keyboard-accessible flat evidence drawer backed by the synthetic ledger in `frontend/lib/data.ts`.
 * Closes on Escape or Close button click and returns focus to its trigger.
 */
export function EvidenceDrawer({
  evidenceId,
  onClose,
  onSelectEvidence,
}: {
  evidenceId: string | null;
  onClose: () => void;
  onSelectEvidence?: (id: string) => void;
}) {
  const ledger = useLedger();
  const closeBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!evidenceId) return;
    closeBtnRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [evidenceId, onClose]);

  if (!evidenceId) return null;

  const record: EvidenceRecord | undefined = ledger.evidence.find((e) => e.id === evidenceId);

  return (
    <div
      className="evidence-drawer-backdrop"
      role="presentation"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <aside
        className="evidence-drawer"
        role="dialog"
        aria-modal="true"
        aria-labelledby="evidence-drawer-title"
      >
        <div className="evidence-drawer-head">
          <div>
            <span className="eyebrow">
              {record ? `${DOMAIN_LABEL[record.domain]} · ${record.id}` : `Source Evidence · ${evidenceId}`}
            </span>
            <h2 id="evidence-drawer-title">
              {record ? record.title : "Evidence record unavailable"}
            </h2>
          </div>
          <button
            ref={closeBtnRef}
            type="button"
            className="btn-ghost btn-sm"
            onClick={onClose}
            aria-label="Close evidence drawer"
          >
            Close <kbd>Esc</kbd>
          </button>
        </div>

        {!record ? (
          <div className="msg err" role="alert">
            No synthetic evidence record was found for <code className="mono">{evidenceId}</code>.
          </div>
        ) : (
          <div className="evidence-drawer-body">
            <div className="evidence-metric-box">
              <span className="kpi-label">{record.metricLabel}</span>
              <span className="evidence-metric-value mono">{record.metricValue}</span>
              <span className="evidence-meta-row">
                Entity <code className="mono">{record.entityId}</code> · Verified by {record.verifiedBy}
              </span>
            </div>

            <section className="evidence-section">
              <h3>Calculation basis</h3>
              <p>{record.calculationBasis}</p>
            </section>

            <section className="evidence-section">
              <h3>Methodology &amp; timestamp</h3>
              <dl className="evidence-dl">
                <div>
                  <dt>Standard</dt>
                  <dd>{record.methodology}</dd>
                </div>
                <div>
                  <dt>Source record ID</dt>
                  <dd className="mono">{record.id}</dd>
                </div>
                <div>
                  <dt>Recorded at</dt>
                  <dd className="mono">{record.recordedAt}</dd>
                </div>
              </dl>
            </section>

            <section className="evidence-section">
              <h3>Linked ledger documents ({record.documents.length})</h3>
              {record.documents.length === 0 ? (
                <div className="empty-box">No supporting documents attached.</div>
              ) : (
                <ul className="evidence-doc-list">
                  {record.documents.map((doc) => (
                    <li key={doc.id}>
                      <div className="evidence-doc-top">
                        <span className="evidence-doc-title">{doc.title}</span>
                        <span className="mono evidence-doc-ref">{doc.reference}</span>
                      </div>
                      <span className="evidence-doc-sub">
                        <span className="mono">{doc.id}</span> · {doc.kind.replace(/_/g, " ")} · {doc.recordedAt.slice(0, 10)}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </section>

            {record.relatedEvidenceIds.length > 0 && (
              <section className="evidence-section">
                <h3>Related evidence records</h3>
                <div className="filter-pills">
                  {record.relatedEvidenceIds.map((relId) => (
                    <button
                      key={relId}
                      type="button"
                      className="filter-pill mono"
                      onClick={() => onSelectEvidence?.(relId)}
                    >
                      {relId}
                    </button>
                  ))}
                </div>
              </section>
            )}
          </div>
        )}
      </aside>
    </div>
  );
}

/**
 * Reusable trigger that links any KPI figure, credit batch, order, retirement, or MRV round
 * to its verifiable source evidence record in `frontend/lib/data.ts`.
 */
export function EvidenceLink({
  evidenceId,
  children,
  className,
  ariaLabel,
  variant = "inline",
}: {
  evidenceId: string;
  children: ReactNode;
  className?: string;
  ariaLabel?: string;
  variant?: "inline" | "kpi" | "pill";
}) {
  const ctx = useEvidenceDrawer();
  const [localOpen, setLocalOpen] = useState(false);
  const [localId, setLocalId] = useState<string>(evidenceId);
  const btnRef = useRef<HTMLButtonElement>(null);

  const handleOpen = () => {
    if (ctx) {
      ctx.openEvidence(evidenceId, btnRef.current);
    } else {
      setLocalId(evidenceId);
      setLocalOpen(true);
    }
  };

  const handleCloseLocal = () => {
    setLocalOpen(false);
    window.requestAnimationFrame(() => {
      btnRef.current?.focus();
    });
  };

  const baseClass =
    variant === "kpi"
      ? "evidence-kpi-trigger"
      : variant === "pill"
        ? "filter-pill mono"
        : "evidence-inline-trigger";

  return (
    <>
      <button
        ref={btnRef}
        type="button"
        className={className ? `${baseClass} ${className}` : baseClass}
        onClick={handleOpen}
        aria-label={ariaLabel ?? `Inspect source evidence ${evidenceId}`}
        aria-haspopup="dialog"
      >
        {children}
      </button>
      {!ctx && localOpen ? (
        <EvidenceDrawer
          evidenceId={localId}
          onClose={handleCloseLocal}
          onSelectEvidence={(id) => setLocalId(id)}
        />
      ) : null}
    </>
  );
}

/**
 * Backwards-compatible standup quote renderer for legacy Standly insight pages.
 */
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
