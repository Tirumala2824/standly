"use client";

import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";

type CallResponse = { status: string; execution_id: string };

export default function CallButton({ employeeId, disabled }: { employeeId: number; disabled: boolean }) {
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  return (
    <div>
      <button
        type="button"
        className="btn-ghost btn-sm"
        disabled={disabled || pending}
        title={disabled ? "Consent required" : "Initiate check-in call"}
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
        {pending ? "Calling…" : "Call"}
      </button>
      {msg && <div className={`msg ${msg.kind}`}>{msg.text}</div>}
    </div>
  );
}
