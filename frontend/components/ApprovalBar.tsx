"use client";

import { useEffect, useId, useRef, useState, useTransition } from "react";
import StatusMessage, { type StatusMessageValue } from "@/components/StatusMessage";

export type ApprovalAction = {
  id: string;
  label: string;
  variant?: "ink" | "ghost";
  /** When true, opens a keyboard-trapped confirmation step before invoking onDecision. */
  requiresConfirmation?: boolean;
  /** Prompt displayed in the confirmation step. */
  confirmPrompt?: string;
  /** Primary button text inside the confirmation step. */
  confirmLabel?: string;
  /** Live-region announcement emitted after the action succeeds. */
  successMessage?: string;
};

const DEFAULT_ACTIONS: readonly ApprovalAction[] = [
  {
    id: "approve",
    label: "Approve batch",
    variant: "ink",
    requiresConfirmation: true,
    confirmPrompt: "Confirm approval to record this Verdo ledger decision.",
    confirmLabel: "Confirm approval",
    successMessage: "Approval recorded.",
  },
  {
    id: "request_revision",
    label: "Request revision",
    variant: "ghost",
    requiresConfirmation: false,
    successMessage: "Revision requested.",
  },
  {
    id: "hold",
    label: "Place on hold",
    variant: "ghost",
    requiresConfirmation: false,
    successMessage: "Record placed on hold.",
  },
];

const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  "textarea:not([disabled])",
  'input:not([disabled]):not([type="hidden"])',
  "select:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(", ");

export type ApprovalBarProps = {
  /** Accessible group label for the approval bar. */
  label?: string;
  /** Human-readable name of the ledger item being decided (used in status messages). */
  itemLabel: string;
  /** Optional custom action set. Defaults to Approve / Request revision / Place on hold. */
  actions?: readonly ApprovalAction[];
  /** Currently recorded decision ID, if any. */
  selectedActionId?: string | null;
  /** Callback executed when a decision is submitted. Throw an Error to announce an alert. */
  onDecision?: (actionId: string) => Promise<void> | void;
  /** Disables all controls in the bar. */
  disabled?: boolean;
};

export default function ApprovalBar({
  label = "Approval controls",
  itemLabel,
  actions = DEFAULT_ACTIONS,
  selectedActionId = null,
  onDecision,
  disabled = false,
}: ApprovalBarProps) {
  const confirmId = useId();
  const [pending, startTransition] = useTransition();
  const [confirming, setConfirming] = useState<ApprovalAction | null>(null);
  const [recordedId, setRecordedId] = useState<string | null>(selectedActionId);
  const [status, setStatus] = useState<StatusMessageValue | null>(null);

  const triggerRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());
  const confirmRegionRef = useRef<HTMLDivElement>(null);
  const confirmButtonRef = useRef<HTMLButtonElement>(null);
  const lastTriggerIdRef = useRef<string | null>(null);

  const activeActionId = selectedActionId ?? recordedId;

  useEffect(() => {
    if (!confirming) return;

    confirmButtonRef.current?.focus();

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        const triggerId = lastTriggerIdRef.current;
        setConfirming(null);
        setStatus({ kind: "info", text: `Cancelled ${confirming.label.toLowerCase()} for ${itemLabel}.` });
        if (triggerId) {
          requestAnimationFrame(() => triggerRefs.current.get(triggerId)?.focus());
        }
        return;
      }

      if (event.key === "Tab" && confirmRegionRef.current) {
        const focusables = Array.from(
          confirmRegionRef.current.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
        );
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        const active = document.activeElement as HTMLElement | null;

        if (event.shiftKey) {
          if (!active || active === first || !confirmRegionRef.current.contains(active)) {
            event.preventDefault();
            last.focus();
          }
        } else if (!active || active === last || !confirmRegionRef.current.contains(active)) {
          event.preventDefault();
          first.focus();
        }
      }
    };

    document.addEventListener("keydown", handleKeyDown, true);
    return () => document.removeEventListener("keydown", handleKeyDown, true);
  }, [confirming, itemLabel]);

  function executeDecision(action: ApprovalAction) {
    setStatus({ kind: "info", text: `Submitting ${action.label.toLowerCase()} for ${itemLabel}…` });
    startTransition(async () => {
      try {
        await onDecision?.(action.id);
        setRecordedId(action.id);
        setConfirming(null);
        setStatus({
          kind: "ok",
          text: action.successMessage
            ? `${action.successMessage} (${itemLabel})`
            : `${action.label} recorded for ${itemLabel}.`,
        });
        const triggerId = lastTriggerIdRef.current;
        if (triggerId) {
          requestAnimationFrame(() => triggerRefs.current.get(triggerId)?.focus());
        }
      } catch (err) {
        const message = err instanceof Error && err.message ? err.message : "Could not record approval decision.";
        setStatus({ kind: "err", text: message });
      }
    });
  }

  function handleActionClick(action: ApprovalAction) {
    lastTriggerIdRef.current = action.id;
    if (action.requiresConfirmation) {
      setConfirming(action);
      return;
    }
    executeDecision(action);
  }

  function handleCancelConfirm() {
    if (!confirming) return;
    const triggerId = lastTriggerIdRef.current;
    const cancelledLabel = confirming.label.toLowerCase();
    setConfirming(null);
    setStatus({ kind: "info", text: `Cancelled ${cancelledLabel} for ${itemLabel}.` });
    if (triggerId) {
      requestAnimationFrame(() => triggerRefs.current.get(triggerId)?.focus());
    }
  }

  return (
    <div className="verdo-approval">
      <div className="verdo-approval-bar" role="group" aria-label={label}>
        {actions.map((action) => {
          const isSelected = activeActionId === action.id;
          const isConfirmOpen = confirming?.id === action.id;
          return (
            <button
              key={action.id}
              ref={(el) => {
                triggerRefs.current.set(action.id, el);
              }}
              type="button"
              className={action.variant === "ink" ? "btn-ink" : "btn-ghost"}
              disabled={disabled || pending}
              aria-pressed={action.requiresConfirmation ? undefined : isSelected}
              aria-expanded={action.requiresConfirmation ? isConfirmOpen : undefined}
              aria-controls={action.requiresConfirmation && isConfirmOpen ? confirmId : undefined}
              onClick={() => handleActionClick(action)}
            >
              {action.label}
            </button>
          );
        })}
      </div>

      {confirming ? (
        <div
          id={confirmId}
          ref={confirmRegionRef}
          className="verdo-approval-confirm"
          role="dialog"
          aria-modal="false"
          aria-label={`Confirm ${confirming.label} for ${itemLabel}`}
        >
          <p className="verdo-approval-prompt">
            {confirming.confirmPrompt ?? `Confirm ${confirming.label.toLowerCase()} for ${itemLabel}.`}
          </p>
          <div className="verdo-approval-confirm-actions">
            <button
              ref={confirmButtonRef}
              type="button"
              className="btn-ink verdo-approval-confirm-btn"
              disabled={pending}
              onClick={() => executeDecision(confirming)}
            >
              {pending ? "Recording…" : confirming.confirmLabel ?? `Confirm ${confirming.label}`}
            </button>
            <button
              type="button"
              className="btn-ghost"
              disabled={pending}
              onClick={handleCancelConfirm}
            >
              Cancel
            </button>
          </div>
        </div>
      ) : null}

      <StatusMessage message={status} />
    </div>
  );
}
