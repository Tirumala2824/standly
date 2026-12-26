"use client";

import { useRouter } from "next/navigation";
import { useCallback, useEffect, useMemo, useRef, useState, useTransition } from "react";
import ActionLink from "@/components/ActionLink";
import RowActionButton from "@/components/RowActionButton";
import UndoToast, { type UndoToastState } from "@/components/UndoToast";
import { errorText, postJSON } from "@/lib/api";
import { formatLabel } from "@/lib/brief";
import type { Action } from "@/lib/types";

const KIND_LABEL: Record<Action["kind"], string> = {
  coordinate_sync: "Coordination sync",
  follow_up_question: "Question for next call",
  relay_eta: "Relay an ETA",
};

export type ActionMutationEvent = {
  kind: "decide" | "revert";
  actionIds: number[];
  decision?: "approved" | "rejected";
};

/** Proposed follow-ups wait here. Approving does exactly what `executes` says, nothing more (rule 5). */
export default function ActionQueue({
  actions,
  canDecide,
  canRevert = false,
  enableBulk = false,
  emptyText = "Nothing waiting for approval.",
  date,
  onActionResult,
}: {
  actions: Action[];
  canDecide: boolean;
  canRevert?: boolean;
  enableBulk?: boolean;
  emptyText?: string;
  date: string;
  onActionResult?: (event: ActionMutationEvent) => void;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<Set<number>>(new Set());
  const [localToast, setLocalToast] = useState<UndoToastState | null>(null);
  const selectAllRef = useRef<HTMLInputElement | null>(null);

  const dismissLocalToast = useCallback(() => setLocalToast(null), []);

  const selectableActions = useMemo(
    () => (enableBulk && canDecide ? actions.filter((a) => a.state === "proposed") : []),
    [actions, canDecide, enableBulk],
  );

  const activeSelectedIds = useMemo(() => {
    if (selectedIds.size === 0) return new Set<number>();
    const valid = new Set(selectableActions.map((a) => a.id));
    const next = new Set<number>();
    for (const id of selectedIds) {
      if (valid.has(id)) next.add(id);
    }
    return next;
  }, [selectedIds, selectableActions]);

  const allSelected = selectableActions.length > 0 && activeSelectedIds.size === selectableActions.length;
  const someSelected = activeSelectedIds.size > 0 && activeSelectedIds.size < selectableActions.length;

  useEffect(() => {
    if (selectAllRef.current) {
      selectAllRef.current.indeterminate = someSelected;
    }
  }, [someSelected]);

  if (actions.length === 0) {
    return (
      <>
        <div className="empty-box">{emptyText}</div>
        {!onActionResult ? <UndoToast toast={localToast} onDismiss={dismissLocalToast} /> : null}
      </>
    );
  }

  const toggleSelect = (id: number) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleSelectAll = () => {
    if (allSelected) {
      setSelectedIds(new Set());
    } else {
      setSelectedIds(new Set(selectableActions.map((a) => a.id)));
    }
  };

  const notifyOrToast = (event: ActionMutationEvent) => {
    if (onActionResult) {
      onActionResult(event);
      return;
    }
    const n = event.actionIds.length;
    if (event.kind === "revert") {
      setLocalToast({
        id: Date.now(),
        message: n === 1 ? "Action reverted to Proposed." : `${n} actions reverted to Proposed.`,
      });
      return;
    }
    const verb = event.decision === "approved" ? "Approved" : "Rejected";
    setLocalToast({
      id: Date.now(),
      message: n === 1 ? `${verb} 1 action.` : `${verb} ${n} actions.`,
      onUndo: async () => {
        const res =
          n === 1
            ? await postJSON(`/api/actions/${event.actionIds[0]}/revert`)
            : await postJSON("/api/actions/batch-revert", { action_ids: event.actionIds });
        if (!res.ok) return errorText(res.data, "Could not undo the action decision");
        router.refresh();
        return null;
      },
    });
  };

  const decide = (id: number, decision: "approved" | "rejected") => {
    setPendingKey(`${id}:${decision}`);
    start(async () => {
      setError(null);
      const res = await postJSON(`/api/actions/${id}/decision`, { decision });
      setPendingKey(null);
      if (!res.ok) {
        setError(errorText(res.data, "Could not save the decision"));
        return;
      }
      setSelectedIds((prev) => {
        if (!prev.has(id)) return prev;
        const next = new Set(prev);
        next.delete(id);
        return next;
      });
      notifyOrToast({ kind: "decide", actionIds: [id], decision });
      router.refresh();
    });
  };

  const batchDecide = (decision: "approved" | "rejected") => {
    const ids = Array.from(activeSelectedIds);
    if (ids.length === 0) return;
    setPendingKey(`batch:${decision}`);
    start(async () => {
      setError(null);
      const res = await postJSON("/api/actions/batch-decision", { action_ids: ids, decision });
      setPendingKey(null);
      if (!res.ok) {
        setError(errorText(res.data, "Could not save batch decision"));
        return;
      }
      setSelectedIds(new Set());
      notifyOrToast({ kind: "decide", actionIds: ids, decision });
      router.refresh();
    });
  };

  const revert = (id: number) => {
    setPendingKey(`${id}:revert`);
    start(async () => {
      setError(null);
      const res = await postJSON(`/api/actions/${id}/revert`);
      setPendingKey(null);
      if (!res.ok) {
        setError(errorText(res.data, "Could not revert the action"));
        return;
      }
      notifyOrToast({ kind: "revert", actionIds: [id] });
      router.refresh();
    });
  };

  return (
    <>
      {selectableActions.length > 0 ? (
        <div className="select-all-bar select-all-bar--compact">
          <label className="select-check">
            <input
              ref={selectAllRef}
              type="checkbox"
              checked={allSelected}
              onChange={toggleSelectAll}
              disabled={pending}
            />
            <span>Select all ({selectableActions.length})</span>
          </label>
          {activeSelectedIds.size > 0 ? (
            <div className="bulk-inline-actions" role="group" aria-label="Bulk action decisions">
              <span className="bulk-count">{activeSelectedIds.size} selected</span>
              <button
                type="button"
                className="btn-ink btn-sm"
                disabled={pending}
                onClick={() => batchDecide("approved")}
              >
                {pending && pendingKey === "batch:approved" ? "Approving…" : "Approve"}
              </button>
              <button
                type="button"
                className="btn-ghost btn-sm"
                disabled={pending}
                onClick={() => batchDecide("rejected")}
              >
                {pending && pendingKey === "batch:rejected" ? "Rejecting…" : "Reject"}
              </button>
              <button
                type="button"
                className="btn-ghost btn-sm"
                disabled={pending}
                onClick={() => setSelectedIds(new Set())}
              >
                Clear
              </button>
            </div>
          ) : null}
        </div>
      ) : null}

      <ul className="side-list">
        {actions.map((a) => {
          const kindLabel = KIND_LABEL[a.kind];
          const actionContext = a.target_name ? `${kindLabel} for ${a.target_name}` : kindLabel;
          const evidenceContext = a.target_name ? `for ${kindLabel} (${a.target_name})` : `for ${kindLabel}`;
          const isDelivered = a.state === "delivered" || a.delivered_call_id != null;
          const isRevertible = canRevert && (a.state === "approved" || a.state === "rejected") && !isDelivered;
          const showCheckbox = enableBulk && canDecide && a.state === "proposed";

          return (
            <li key={a.id}>
              <div className="side-row">
                <div className="side-row-lead">
                  {showCheckbox ? (
                    <label className="select-check">
                      <input
                        type="checkbox"
                        checked={activeSelectedIds.has(a.id)}
                        onChange={() => toggleSelect(a.id)}
                        disabled={pending}
                        aria-label={`Select action: ${actionContext}`}
                      />
                    </label>
                  ) : null}
                  <div>
                    <span className="side-title">{kindLabel}</span>
                    <span className="side-sub">
                      {formatLabel(a.state)}
                      {a.decided_by ? ` by ${a.decided_by}` : ""}
                      {a.target_name ? ` · for ${a.target_name}` : ""}
                    </span>
                  </div>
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
              {isRevertible ? (
                <div className="side-actions">
                  <RowActionButton
                    variant="ghost"
                    entityContext={actionContext}
                    pending={pending && pendingKey === `${a.id}:revert`}
                    pendingLabel="Reverting"
                    disabled={pending}
                    onClick={() => revert(a.id)}
                  >
                    Revert
                  </RowActionButton>
                </div>
              ) : null}
              {isDelivered ? (
                <div className="side-actions">
                  <span className="locked-chip" aria-label="Delivered on a call; cannot be reverted">
                    Delivered · locked
                  </span>
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>
      {error && <div className="msg err" role="alert">{error}</div>}
      {!onActionResult ? <UndoToast toast={localToast} onDismiss={dismissLocalToast} /> : null}
    </>
  );
}
