"use client";

import { useState, useTransition } from "react";
import { postJSON } from "@/lib/api";

type CallResponse = { status: string; execution_id: string };
type ErrorResponse = { detail: string };

export default function CallButton({ employeeId, disabled }: { employeeId: number; disabled: boolean }) {
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  return (
    <div>
      <button
        type="button"
        className="btn-primary"
        style={{ padding: "6px 12px", fontSize: 11 }}
        disabled={disabled || pending}
        title={disabled ? "Consent required before calling" : "Start a Scrum check-in call"}
        onClick={() =>
          start(async () => {
            setMsg(null);
            const res = await postJSON<CallResponse>("/api/calls/initiate", { employee_id: employeeId });
            if (res.ok) {
              const ok = res.data as CallResponse;
              setMsg({ kind: "ok", text: ok.status === "dry_run" ? "Dry run recorded" : "Call queued" });
            } else {
              setMsg({ kind: "err", text: (res.data as ErrorResponse).detail ?? "Call failed" });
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
