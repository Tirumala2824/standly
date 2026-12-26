"use client";

import { useRouter } from "next/navigation";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState, useTransition } from "react";
import ActionQueue, { type ActionMutationEvent } from "@/components/ActionQueue";
import InsightCard from "@/components/InsightCard";
import { DISMISS_REASONS } from "@/components/ReviewControls";
import UndoToast, { type UndoToastState } from "@/components/UndoToast";
import { errorText, postJSON } from "@/lib/api";
import type { Action, DismissReason, Insight, ReviewDecision } from "@/lib/types";

const DECISION_LABEL: Record<ReviewDecision, string> = {
  accepted: "Accepted",
  resolved: "Marked resolved",
  deferred: "Deferred",
  dismissed: "Dismissed",
  clarification_requested: "Queued follow-up question for",
  edited: "Saved interpretation for",
  reopened: "Reopened",
};

/**
 * Focused client wrapper for /review isolating multi-select triage state and
 * the shared 10-second Undo toast while keeping app/review/page.tsx a Server Component.
 */
export default function ReviewWorkspace({
  insights,
  proposedActions,
  decidedActions,
  filterLabel,
  date,
  canReview,
  outcomesSlot,
}: {
  insights: Insight[];
  proposedActions: Action[];
  decidedActions: Action[];
  filterLabel: string;
  date: string;
  canReview: boolean;
  outcomesSlot: ReactNode;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [showDismissForm, setShowDismissForm] = useState(false);
  const [dismissReason, setDismissReason] = useState<DismissReason>("already_resolved");
  const [dismissNote, setDismissNote] = useState("");
  const [bulkError, setBulkError] = useState<string | null>(null);
  const [toast, setToast] = useState<UndoToastState | null>(null);
  const selectAllRef = useRef<HTMLInputElement | null>(null);

  const dismissToast = useCallback(() => setToast(null), []);

  const activeSelectedIds = useMemo(() => {
    if (selectedIds.size === 0) return new Set<string>();
    const visibleIds = new Set(insights.map((i) => i.id));
    const next = new Set<string>();
    for (const id of selectedIds) {
      if (visibleIds.has(id)) next.add(id);
    }
    return next;
  }, [selectedIds, insights]);

  const allSelected = insights.length > 0 && activeSelectedIds.size === insights.length;
  const someSelected = activeSelectedIds.size > 0 && activeSelectedIds.size < insights.length;

  useEffect(() => {
    if (selectAllRef.current) {
      selectAllRef.current.indeterminate = someSelected;
    }
  }, [someSelected]);

  const clearSelection = () => {
    setSelectedIds(new Set());
    setShowDismissForm(false);
    setDismissNote("");
    setBulkError(null);
  };

  const selectedNonOpen = insights.some(
    (i) => activeSelectedIds.has(i.id) && (i.state ?? "open") !== "open",
  );

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleSelectAll = () => {
    if (allSelected) {
      clearSelection();
    } else {
      setSelectedIds(new Set(insights.map((i) => i.id)));
    }
  };

  const showInsightUndoToast = useCallback(
    (insightIds: string[], decision: ReviewDecision) => {
      const count = insightIds.length;
      const itemText = count === 1 ? "1 insight" : `${count} insights`;
      const verb = DECISION_LABEL[decision] ?? "Updated";
      setToast({
        id: Date.now(),
        message: `${verb} ${itemText}.`,
        onUndo:
          decision === "reopened"
            ? undefined
            : async () => {
                const res =
                  count === 1
                    ? await postJSON(`/api/insights/${encodeURIComponent(insightIds[0])}/review`, {
                        decision: "reopened",
                        as_of: date,
                      })
                    : await postJSON("/api/insights/batch-review", {
                        insight_ids: insightIds,
                        decision: "reopened",
                        as_of: date,
                      });
                if (!res.ok) {
                  return errorText(res.data, "Could not undo the review decision");
                }
                router.refresh();
                return null;
              },
      });
    },
    [date, router],
  );

  const handleSingleInsightDecision = useCallback(
    (insightId: string, decision: ReviewDecision) => {
      setSelectedIds((prev) => {
        if (!prev.has(insightId)) return prev;
        const next = new Set(prev);
        next.delete(insightId);
        return next;
      });
      showInsightUndoToast([insightId], decision);
    },
    [showInsightUndoToast],
  );

  const submitBatchInsights = (
    decision: "accepted" | "resolved" | "deferred" | "dismissed" | "reopened",
  ) => {
    const ids = Array.from(activeSelectedIds);
    if (ids.length === 0) return;
    start(async () => {
      setBulkError(null);
      const payload: Record<string, unknown> = {
        insight_ids: ids,
        decision,
        as_of: date,
      };
      if (decision === "dismissed") {
        payload.reason = dismissReason;
        payload.note = dismissNote.trim() || null;
      }
      const res = await postJSON("/api/insights/batch-review", payload);
      if (!res.ok) {
        setBulkError(errorText(res.data, "Could not apply batch review"));
        return;
      }
      setSelectedIds(new Set());
      setShowDismissForm(false);
      setDismissNote("");
      showInsightUndoToast(ids, decision);
      router.refresh();
    });
  };

  const handleActionResult = useCallback(
    (event: ActionMutationEvent) => {
      const n = event.actionIds.length;
      const itemText = n === 1 ? "1 action" : `${n} actions`;
      if (event.kind === "revert") {
        setToast({
          id: Date.now(),
          message: `Reverted ${itemText} to Proposed.`,
        });
        return;
      }
      const verb = event.decision === "approved" ? "Approved" : "Rejected";
      setToast({
        id: Date.now(),
        message: `${verb} ${itemText}.`,
        onUndo: async () => {
          const res =
            n === 1
              ? await postJSON(`/api/actions/${event.actionIds[0]}/revert`)
              : await postJSON("/api/actions/batch-revert", { action_ids: event.actionIds });
          if (!res.ok) {
            return errorText(res.data, "Could not undo the action decision");
          }
          router.refresh();
          return null;
        },
      });
    },
    [router],
  );

  return (
    <>
      <div className="dash-grid">
        <section className="dash-col" aria-labelledby="review-insights-h">
          <h2 id="review-insights-h" className="sr-only">
            Insights ({filterLabel})
          </h2>
          {insights.length === 0 ? (
            <div className="empty-box">Nothing in “{filterLabel}” for this day.</div>
          ) : (
            <div className="insight-list">
              {canReview ? (
                <div className="select-all-bar">
                  <label className="select-check">
                    <input
                      ref={selectAllRef}
                      type="checkbox"
                      checked={allSelected}
                      onChange={toggleSelectAll}
                      disabled={pending}
                    />
                    <span>Select all ({insights.length})</span>
                  </label>
                  {activeSelectedIds.size > 0 ? (
                    <span className="bulk-count">{activeSelectedIds.size} selected</span>
                  ) : null}
                </div>
              ) : null}

              {canReview && activeSelectedIds.size > 0 ? (
                <div className="bulk-bar" role="region" aria-label="Bulk insight triage">
                  <div className="bulk-bar-row">
                    <span className="bulk-count">{activeSelectedIds.size} selected</span>
                    <div className="bulk-bar-actions" role="group" aria-label="Apply decision to selected insights">
                      {selectedNonOpen ? (
                        <button
                          type="button"
                          className="btn-ink btn-sm"
                          disabled={pending}
                          onClick={() => submitBatchInsights("reopened")}
                        >
                          Reopen
                        </button>
                      ) : null}
                      <button
                        type="button"
                        className={selectedNonOpen ? "btn-ghost btn-sm" : "btn-ink btn-sm"}
                        disabled={pending}
                        onClick={() => submitBatchInsights("accepted")}
                      >
                        Accept
                      </button>
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        disabled={pending}
                        onClick={() => submitBatchInsights("resolved")}
                      >
                        Mark resolved
                      </button>
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        disabled={pending}
                        onClick={() => submitBatchInsights("deferred")}
                      >
                        Not now
                      </button>
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        disabled={pending}
                        aria-expanded={showDismissForm}
                        onClick={() => setShowDismissForm((v) => !v)}
                      >
                        Dismiss…
                      </button>
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        disabled={pending}
                        onClick={clearSelection}
                      >
                        Clear
                      </button>
                    </div>
                  </div>

                  {showDismissForm ? (
                    <div className="review-form bulk-dismiss-form">
                      <label className="field-label">
                        Shared dismiss reason for {activeSelectedIds.size} selected insight
                        {activeSelectedIds.size === 1 ? "" : "s"}
                        <select
                          value={dismissReason}
                          onChange={(e) => setDismissReason(e.target.value as DismissReason)}
                          disabled={pending}
                        >
                          {DISMISS_REASONS.map((r) => (
                            <option key={r.value} value={r.value}>
                              {r.label}
                            </option>
                          ))}
                        </select>
                      </label>
                      <input
                        placeholder="Optional note"
                        value={dismissNote}
                        onChange={(e) => setDismissNote(e.target.value)}
                        maxLength={300}
                        aria-label="Bulk dismiss note"
                        disabled={pending}
                      />
                      <div>
                        <button
                          type="button"
                          className="btn-ink btn-sm"
                          disabled={pending}
                          onClick={() => submitBatchInsights("dismissed")}
                        >
                          {pending ? "Saving…" : `Dismiss ${activeSelectedIds.size}`}
                        </button>
                      </div>
                    </div>
                  ) : null}

                  {bulkError ? (
                    <div className="msg err" role="alert">
                      {bulkError}
                    </div>
                  ) : null}
                </div>
              ) : null}

              {insights.map((i) => (
                <InsightCard
                  key={i.id}
                  insight={i}
                  date={date}
                  canReview={canReview}
                  quoteLimit={3}
                  selectable={canReview}
                  selected={activeSelectedIds.has(i.id)}
                  onToggleSelect={toggleSelect}
                  onDecisionSaved={handleSingleInsightDecision}
                />
              ))}
            </div>
          )}
        </section>

        <div className="dash-col">
          <section className="panel">
            <div className="panel-head">
              <h2>Approval queue</h2>
              <span className="count">{proposedActions.length} proposed</span>
            </div>
            <ActionQueue
              actions={proposedActions}
              canDecide={canReview}
              enableBulk={canReview}
              date={date}
              onActionResult={handleActionResult}
            />
          </section>
          <section className="panel">
            <div className="panel-head">
              <h2>Decided</h2>
              <span className="count">{decidedActions.length}</span>
            </div>
            <ActionQueue
              actions={decidedActions.slice(0, 8)}
              canDecide={false}
              canRevert={canReview}
              emptyText="No decided actions yet."
              date={date}
              onActionResult={handleActionResult}
            />
          </section>
          {outcomesSlot}
        </div>
      </div>

      <UndoToast toast={toast} onDismiss={dismissToast} />
    </>
  );
}
