"use client";

import { useRouter } from "next/navigation";
import { useRef, useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import { useDisclosureFocus } from "@/lib/useDisclosureFocus";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

/** Lead verification and match correction. Reported done is never treated as verified on its own. */
export default function CommitmentActions({
  id,
  status,
  verified,
  canAct,
}: {
  id: number;
  status: string;
  verified: boolean;
  canAct: boolean;
}) {
  const router = useRouter();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const groupRef = useRef<HTMLDivElement>(null);
  const firstOptionRef = useRef<HTMLButtonElement>(null);
  const [pending, start] = useTransition();
  const [fixing, setFixing] = useState(false);
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

  useDisclosureFocus({
    open: canAct && fixing,
    pending,
    containerRef: groupRef,
    initialFocus: firstOptionRef,
    returnFocus: triggerRef,
    onClose: () => setFixing(false),
  });

  if (!canAct) return verified ? null : <span className="verify-note">Needs a Tech Lead to verify</span>;

  const run = (path: string, body?: unknown, ok = "Saved") =>
    start(async () => {
      setMsg(null);
      const res = await postJSON(path, body);
      setMsg(res.ok ? { kind: "ok", text: ok } : { kind: "err", text: errorText(res.data, "Failed") });
      setFixing(false);
      router.refresh();
    });

  return (
    <div style={{ display: "grid", gap: 6, justifyItems: "end" }}>
      <div className="side-actions" style={{ marginTop: 0 }}>
        {status === "reported_done" && !verified ? (
          <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={() => run(`/api/commitments/${id}/verify`, undefined, "Verified")}>
            Verify done
          </button>
        ) : null}
        <button ref={triggerRef} type="button" className="btn-ghost btn-sm" disabled={pending} aria-expanded={fixing} onClick={() => setFixing((v) => !v)}>
          Wrong match?
        </button>
      </div>
      {fixing ? (
        <div ref={groupRef} className="side-actions" style={{ marginTop: 0 }} role="group" aria-label="Correct status">
          {(["open", "in_progress", "reported_done"] as const)
            .filter((s) => s !== status)
            .map((s, idx) => (
              <button
                key={s}
                ref={idx === 0 ? firstOptionRef : undefined}
                type="button"
                className="btn-ghost btn-sm"
                disabled={pending}
                onClick={() => run(`/api/commitments/${id}/status`, { status: s, note: "corrected from the commitment timeline" }, "Corrected")}
              >
                Set {s.replace("_", " ")}
              </button>
            ))}
        </div>
      ) : null}
      <StatusMessage message={msg} />
    </div>
  );
}
