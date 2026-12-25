"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import RowActionButton from "@/components/RowActionButton";
import { errorText, postJSON } from "@/lib/api";

type Result = { status: string; source: string; execution_id: string };

/** Place a call (live or dry run, decided by the backend) or skip today. Guards run server-side. */
export default function CallControls({
  employeeId,
  employeeName,
  consent,
  canCall,
  skipping,
}: {
  employeeId: number;
  employeeName: string;
  consent: boolean;
  canCall: boolean;
  skipping?: boolean;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [pendingAction, setPendingAction] = useState<"call" | "skip" | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  if (!canCall) return null;
  if (!consent) return <span className="explain">No consent: Standly will not call</span>;
  if (skipping) return <span className="explain">Skipping today</span>;

  const call = () => {
    setPendingAction("call");
    start(async () => {
      setMsg(null);
      const res = await postJSON<Result>("/api/calls/initiate", { employee_id: employeeId });
      if (res.ok) {
        const r = res.data as Result;
        setMsg({ kind: "ok", text: r.source === "live" ? "Bolna call queued" : "Dry run recorded (not dialled)" });
      } else {
        setMsg({ kind: "err", text: errorText(res.data, "Call blocked") });
      }
      setPendingAction(null);
      router.refresh();
    });
  };

  const skip = () => {
    setPendingAction("skip");
    start(async () => {
      const res = await postJSON(`/api/employees/${employeeId}/skip-today`);
      setMsg(res.ok ? { kind: "ok", text: "Skipping today" } : { kind: "err", text: errorText(res.data, "Failed") });
      setPendingAction(null);
      router.refresh();
    });
  };

  return (
    <div>
      <div className="side-actions" style={{ marginTop: 0 }}>
        <RowActionButton
          entityContext={employeeName}
          pending={pending && pendingAction === "call"}
          pendingLabel="Calling"
          disabled={pending}
          onClick={call}
        >
          Call
        </RowActionButton>
        <RowActionButton
          entityContext={employeeName}
          pending={pending && pendingAction === "skip"}
          pendingLabel="Skipping"
          disabled={pending}
          onClick={skip}
        >
          Skip today
        </RowActionButton>
      </div>
      <div role="status" aria-live="polite">
        {msg && <div className={`msg ${msg.kind}`}>{msg.text}</div>}
      </div>
    </div>
  );
}
