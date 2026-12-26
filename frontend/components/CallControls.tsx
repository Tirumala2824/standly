"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

type Result = { status: string; source: string; execution_id: string };

/** Place a call (live or dry run, decided by the backend) or skip today. Guards run server-side. */
export default function CallControls({
  employeeId,
  consent,
  canCall,
  skipping,
}: {
  employeeId: number;
  consent: boolean;
  canCall: boolean;
  skipping?: boolean;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

  if (!canCall) return null;
  if (!consent) return <span className="explain">No consent: Standly will not call</span>;
  if (skipping) return <span className="explain">Skipping today</span>;

  const call = () =>
    start(async () => {
      setMsg(null);
      const res = await postJSON<Result>("/api/calls/initiate", { employee_id: employeeId });
      if (res.ok) {
        const r = res.data as Result;
        setMsg({ kind: "ok", text: r.source === "live" ? "Bolna call queued" : "Dry run recorded (not dialled)" });
      } else {
        setMsg({ kind: "err", text: errorText(res.data, "Call blocked") });
      }
      router.refresh();
    });

  const skip = () =>
    start(async () => {
      setMsg(null);
      const res = await postJSON(`/api/employees/${employeeId}/skip-today`);
      setMsg(res.ok ? { kind: "ok", text: "Skipping today" } : { kind: "err", text: errorText(res.data, "Failed") });
      router.refresh();
    });

  return (
    <div>
      <div className="side-actions" style={{ marginTop: 0 }}>
        <button type="button" className="btn-ghost btn-sm" disabled={pending} onClick={call}>
          {pending ? "…" : "Call"}
        </button>
        <button type="button" className="btn-ghost btn-sm" disabled={pending} onClick={skip}>
          Skip today
        </button>
      </div>
      <StatusMessage message={msg} />
    </div>
  );
}
