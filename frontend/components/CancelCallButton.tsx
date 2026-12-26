"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";

export default function CancelCallButton({
  callId,
  compact = false,
}: {
  callId: number;
  compact?: boolean;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [err, setErr] = useState<string | null>(null);

  const onCancel = () =>
    start(async () => {
      setErr(null);
      const res = await postJSON(`/api/calls/${callId}/cancel`);
      if (!res.ok) {
        setErr(errorText(res.data, "Could not cancel call"));
        return;
      }
      router.refresh();
    });

  return (
    <span style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
      <button
        type="button"
        className="btn-ghost btn-sm"
        disabled={pending}
        onClick={onCancel}
      >
        {pending ? "Cancelling…" : compact ? "Cancel" : "Cancel call"}
      </button>
      {err ? (
        <span className="msg err" role="alert" style={{ margin: 0 }}>
          {err}
        </span>
      ) : null}
    </span>
  );
}
