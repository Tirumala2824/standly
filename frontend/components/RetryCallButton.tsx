"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import RowActionButton, { type RowActionButtonVariant } from "@/components/RowActionButton";
import StatusMessage, { type StatusMessageValue } from "@/components/StatusMessage";
import { errorText, postJSON } from "@/lib/api";

type InitiateResult = {
  call_id?: number;
  execution_id?: string;
  status: string;
  source: string;
};

/** Manually retry a failed/unanswered call via POST /api/calls/initiate. Guards run server-side. */
export default function RetryCallButton({
  employeeId,
  employeeName,
  compact = false,
  variant = "ghost",
}: {
  employeeId: number;
  employeeName: string;
  compact?: boolean;
  variant?: RowActionButtonVariant;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

  const onRetry = () =>
    start(async () => {
      setMsg(null);
      const res = await postJSON<InitiateResult>("/api/calls/initiate", {
        employee_id: employeeId,
      });
      if (res.ok) {
        const r = res.data as InitiateResult;
        setMsg({
          kind: "ok",
          text:
            r.source === "live"
              ? "Retry call queued"
              : "Simulated retry recorded",
        });
        router.refresh();
      } else {
        setMsg({
          kind: "err",
          text: errorText(res.data, "Could not retry call"),
        });
      }
    });

  return (
    <span style={{ display: "inline-flex", flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
      <RowActionButton
        entityContext={`for ${employeeName}`}
        variant={variant}
        pending={pending}
        pendingLabel="Retrying"
        onClick={onRetry}
      >
        {compact ? "Retry" : "Retry call"}
      </RowActionButton>
      <StatusMessage message={msg} as="span" />
    </span>
  );
}
