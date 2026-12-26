"use client";

import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

type CallResponse = { status: string; execution_id: string };

export default function CallButton({ employeeId, disabled }: { employeeId: number; disabled: boolean }) {
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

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
      <StatusMessage message={msg} />
    </div>
  );
}
