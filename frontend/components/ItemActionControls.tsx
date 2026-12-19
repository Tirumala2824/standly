"use client";

import { useState } from "react";

export default function ItemActionControls({ actionText }: { actionText: string }) {
  const [choice, setChoice] = useState<"accepted" | "deferred" | null>(null);

  return (
    <div className="next-step-panel">
      <span className="eyebrow">Suggested next step</span>
      <p>{actionText}</p>
      <div className="step-actions">
        <button
          type="button"
          className="btn-primary"
          onClick={() => setChoice("accepted")}
          aria-pressed={choice === "accepted"}
        >
          Accept
        </button>
        <button
          type="button"
          className="btn-secondary"
          onClick={() => setChoice("deferred")}
          aria-pressed={choice === "deferred"}
        >
          Not now
        </button>
      </div>
      {choice === "accepted" && (
        <div className="decision-note" role="status">
          Marked as chosen for follow-up. Nothing was sent automatically.
        </div>
      )}
      {choice === "deferred" && (
        <div className="decision-note deferred" role="status">
          Left open for later. Nothing was sent.
        </div>
      )}
    </div>
  );
}
