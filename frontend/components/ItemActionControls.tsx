"use client";

import { useState } from "react";

export default function ItemActionControls({ actionText }: { actionText: string }) {
  const [choice, setChoice] = useState<"accepted" | "deferred" | null>(null);

  return (
    <div className="step-panel">
      <span className="sticker" style={{ width: "fit-content" }}>
        Next step
      </span>
      <p>{actionText}</p>
      <div className="step-btns">
        <button
          type="button"
          className="btn-ink"
          onClick={() => setChoice("accepted")}
          aria-pressed={choice === "accepted"}
        >
          Accept
        </button>
        <button
          type="button"
          className="btn-ghost"
          onClick={() => setChoice("deferred")}
          aria-pressed={choice === "deferred"}
        >
          Not now
        </button>
      </div>
      {choice === "accepted" && (
        <div className="decision-banner" role="status">
          Chosen locally — nothing sent automatically.
        </div>
      )}
      {choice === "deferred" && (
        <div className="decision-banner" role="status">
          Deferred locally — nothing sent.
        </div>
      )}
    </div>
  );
}
