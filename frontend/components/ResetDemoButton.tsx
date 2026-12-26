"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

export default function ResetDemoButton() {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  return (
    <span className="side-actions" style={{ marginTop: 0 }}>
      <button
        type="button"
        className="btn-ghost btn-sm"
        disabled={pending}
        onClick={() => {
          if (!window.confirm("Reset the demo to its seeded state? Reviews, approvals and simulated calls are removed.")) return;
          start(async () => {
            const res = await postJSON("/api/demo/reset");
            setMsg(
              res.ok
                ? { kind: "ok", text: "Demo reset" }
                : { kind: "err", text: errorText(res.data, "Reset failed") },
            );
            router.refresh();
          });
        }}
      >
        {pending ? "Resetting…" : "Reset demo"}
      </button>
      <StatusMessage as="span" message={msg} />
    </span>
  );
}
