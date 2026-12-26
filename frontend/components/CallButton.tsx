"use client";

import { useState, useTransition } from "react";
import RowActionButton from "@/components/RowActionButton";
import { errorText, postJSON } from "@/lib/api";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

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
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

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
      <StatusMessage message={msg} />
    </div>
  );
}
