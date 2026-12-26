"use client";

import { useEffect, useRef, useState } from "react";

export type UndoToastState = {
  id: number;
  message: string;
  onUndo?: () => Promise<string | null>;
};

const AUTO_DISMISS_MS = 10_000;

function UndoToastCard({
  toast,
  onDismiss,
}: {
  toast: UndoToastState;
  onDismiss: () => void;
}) {
  const [undoing, setUndoing] = useState(false);
  const [undoError, setUndoError] = useState<string | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    timerRef.current = setTimeout(() => {
      onDismiss();
    }, AUTO_DISMISS_MS);
    return () => {
      if (timerRef.current) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [onDismiss]);

  const handleUndo = async () => {
    if (!toast.onUndo || undoing) return;
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setUndoing(true);
    setUndoError(null);
    const err = await toast.onUndo();
    setUndoing(false);
    if (err) {
      setUndoError(err);
      timerRef.current = setTimeout(() => {
        onDismiss();
      }, AUTO_DISMISS_MS);
      return;
    }
    onDismiss();
  };

  return (
    <div className="undo-toast">
      <div className="undo-toast-body">
        <span className="undo-toast-msg">{toast.message}</span>
        {undoError ? (
          <span className="undo-toast-err" role="alert">
            {undoError}
          </span>
        ) : null}
      </div>
      <div className="undo-toast-actions">
        {toast.onUndo ? (
          <button
            type="button"
            className="undo-toast-btn"
            disabled={undoing}
            onClick={handleUndo}
          >
            {undoing ? "Undoing…" : "Undo"}
          </button>
        ) : null}
        <button
          type="button"
          className="undo-toast-close"
          aria-label="Dismiss notification"
          disabled={undoing}
          onClick={onDismiss}
        >
          ×
        </button>
      </div>
    </div>
  );
}

/**
 * Accessible live-region toast shown after single or bulk triage decisions.
 * Stays visible for 10 seconds with an optional Undo action.
 */
export default function UndoToast({
  toast,
  onDismiss,
}: {
  toast: UndoToastState | null;
  onDismiss: () => void;
}) {
  return (
    <div className="undo-toast-region" role="status" aria-live="polite" aria-atomic="true">
      {toast ? <UndoToastCard key={toast.id} toast={toast} onDismiss={onDismiss} /> : null}
    </div>
  );
}
