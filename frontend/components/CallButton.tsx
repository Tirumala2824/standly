"use client";

import { useState, useTransition } from "react";
import RowActionButton from "@/components/RowActionButton";
import { errorText, postJSON } from "@/lib/api";

type CallResponse = { status: string; execution_id: string };

export default function CallButton({
  employeeId,
  employeeName,
  disabled,
}: {
  employeeId: number;
  employeeName: string;
  disabled: boolean;
}) {
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  return (
    <div>
      <RowActionButton
        entityContext={employeeName}
        disabled={disabled}
        pending={pending}
        pendingLabel="Calling"
        disabledReason={disabled ? "Consent required" : undefined}
        onClick={() =>
          start(async () => {
            setMsg(null);
            const res = await postJSON<CallResponse>("/api/calls/initiate", { employee_id: employeeId });
            if (res.ok) {
              const ok = res.data as CallResponse;
              setMsg({ kind: "ok", text: ok.status });
            } else {
              setMsg({ kind: "err", text: errorText(res.data, "Call failed") });
            }
          })
        }
      >
        Call
      </RowActionButton>
      <div role="status" aria-live="polite">
        {msg && <div className={`msg ${msg.kind}`}>{msg.text}</div>}
      </div>
    </div>
  );
}
