"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";

export default function ResetDemoButton() {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<string | null>(null);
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
            setMsg(res.ok ? "Demo reset" : errorText(res.data, "Reset failed"));
            router.refresh();
          });
        }}
      >
        {pending ? "Resetting…" : "Reset demo"}
      </button>
      {msg ? <span className="cell-muted" role="status">{msg}</span> : null}
    </span>
  );
}
